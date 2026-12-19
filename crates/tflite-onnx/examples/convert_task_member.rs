//! Developer tool (GitHub #680): converts one member of a `.task` bundle to an ONNX file so the
//! conversion can be compared with the TFLite reference interpreter offline.
//!
//! Usage: `cargo run -p soos-tflite-onnx --example convert_task_member -- <bundle.task>
//! <member.tflite> <out.onnx>`

use std::process::ExitCode;

fn run() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [bundle, member, out] = args.as_slice() else {
        return Err("usage: convert_task_member <bundle.task> <member.tflite> <out.onnx>".into());
    };
    let bytes = std::fs::read(bundle).map_err(|e| format!("read {bundle}: {e}"))?;
    let tflite = soos_tflite_onnx::bundle_member(&bytes, member).map_err(|e| e.to_string())?;
    let onnx = soos_tflite_onnx::tflite_to_onnx(tflite).map_err(|e| e.to_string())?;
    std::fs::write(out, onnx).map_err(|e| format!("write {out}: {e}"))
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
