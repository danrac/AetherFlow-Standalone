use aetherflow_headless::agents::{qwen::LocalQwen, Reasoner};
use std::path::PathBuf;
pub struct TracedLocalModel {
    pub inner: LocalQwen,
    pub output: PathBuf,
    pub turn: u32,
    pub archived_review: bool,
}
impl Reasoner for TracedLocalModel {
    fn tool_schema_mode(&self) -> aetherflow_headless::agents::ToolSchemaMode {
        self.inner.tool_schema_mode()
    }

    fn start(&mut self, request: serde_json::Value) -> Result<(), String> {
        use std::io::Write;
        self.turn += 1;
        let path = self
            .output
            .join(format!("model-request-{:03}.json", self.turn));
        let mut file = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .map_err(|e| e.to_string())?;
        file.write_all(&serde_json::to_vec_pretty(&request).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        self.inner.start(request)
    }
    fn poll(&mut self) -> Option<Result<serde_json::Value, String>> {
        self.inner.poll()
    }
    fn start_review(
        &mut self,
        request: &aetherflow_headless::vision_review::Request,
    ) -> Result<(), String> {
        {
            let (payload, evidence) =
                request.render_payload(&std::sync::atomic::AtomicBool::new(false))?;
            std::fs::write(
                self.output
                    .join(format!("review-turn-{:03}-payload.json", self.turn)),
                serde_json::to_vec(&payload).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            std::fs::write(
                self.output
                    .join(format!("review-turn-{:03}-evidence.json", self.turn)),
                serde_json::to_vec_pretty(&evidence).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
        }
        if !self.archived_review {
            let (payload, evidence) =
                request.render_payload(&std::sync::atomic::AtomicBool::new(false))?;
            std::fs::write(
                self.output.join("first-review-payload.json"),
                serde_json::to_vec(&payload).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            std::fs::write(
                self.output.join("first-review-evidence.json"),
                serde_json::to_vec_pretty(&evidence).map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            self.archived_review = true;
        }
        self.inner.start_review(request)
    }
    fn cancel(&mut self) {
        self.inner.cancel();
    }
    fn receipt(&self) -> serde_json::Value {
        self.inner.receipt()
    }
}
