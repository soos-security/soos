# Architect Specification: Infrared Lamp Driven While the Camera Streams (GitHub #1002)

Branch `feat/ir-lamp-drive`. Matrix ILP1–ILP9. Part of split item 4 of #353. Reuses, unchanged,
`XuEmitterDescriptor`, `UvcXuEmitter`, `UvcXuDevice` and `[camera.ir_emitter]` of #378.

## 1. Facts

- Real module `3277:0018`: with the configured control on, frames alternate unlit and lit (mean luma
  `0, 47, 0, 47` in the dark). With the control as found, the picture is black (`6, 6, 6`).
- `VisionError::IrLivenessGateFailed` on one capture vetoes the request
  (`crates/daemon/src/consensus.rs`), so an unlit frame that still shows a face denies it.

## 2. Types (`crates/camera-v4l/src/ir_lamp.rs`, no `unsafe`, no I/O of its own)

- `light(control, usb_id, descriptor) -> Result<UvcXuEmitter<C>, LampError>`: USB id check first,
  then `UvcXuEmitter::open`, `set(On)`, read back. The returned guard writes the original value
  back when dropped; so does every error after the write.
- `UnlitFilter::is_unlit(mean) -> bool`: `true` for the first frame of a stream and for a frame at
  least `UNLIT_LUMA_GAP` (3) darker than the brightest of the three frames before it,
  except one at least 3 brighter than the frame just before it, and never more than 3 in a row.
- `mean_luma(buf) -> u8`: mean of one byte in `LUMA_STEP` (61).
- `CameraConfig::ir_emitter: Option<XuEmitterDescriptor>`, `None` by default;
  `IrEmitterSettings::active_descriptor()` is `Some` only with `mode = "auto"`.

## 3. Supervisor

`open_and_stream`, after the identity pin, the image controls and the frame rate, just before the
MMAP stream: when a descriptor is configured, the node is `Infrared`, its driver is `uvcvideo` and
frames are 8-bit `Grey`, open the control on the same node and light it. Any failure is one warning
and a stream without the lamp. The guard lives until the stream is torn down.

`run_capture_loop` gives every buffer to the filter (warm-up and throttled buffers included) and
skips an unlit one after the warm-up, shutdown and standby checks. A skipped buffer is not a
rejection and consumes no sequence.

## 4. Threats and constraints (audit)

| # | Constraint |
|---|---|
| C1 | No request reaches a camera whose USB id differs from the configured one, or a node that is not `Infrared` and `uvcvideo`. |
| C2 | The control descriptor has the same device number as the streaming descriptor; otherwise nothing is written. |
| C3 | A lamp failure returns no `CameraError`: availability is that of today and the infrared gate still refuses a dark face. |
| C4 | The filter removes captures, so it also removes vetoes: one spoof capture refuses a request, and a withheld frame is never judged. Whoever controls the light of the scene can influence which frames are withheld, in steady light too. Accepted: the consensus already samples the stream, every published frame still passes the same gate, PAD and threshold, and `k` consecutive captures must all pass. No refusal of a published frame is lifted. |
| C5 | The filter cannot starve the stream: at most 3 frames are withheld in a row, a frame at least 3 levels brighter than the one just before it is always published, and so is a frame at least as bright as the three before it. |
| C6 | The original value is written back on standby, shutdown, stream error and panic (drop). `SIGKILL` or a power cut may leave the control on. The next stream then takes the lit value for the original and keeps writing it back until the camera is replugged or the host restarts; the lamp lights only while some program streams from the camera. |
| C7 | No log line carries a payload, a control value, a luma or a frame. |
| C8 | Another seat user can change the control during a stream: frames go dark and face unlock fails closed (known, #537). The control is written again at the next stream. |
| C9 | Requests per stream: at most 6 (`GET_INFO`, `GET_LEN`, `GET_CUR`, `SET_CUR`, `GET_CUR`, one restore). They run on the capture thread, so a module that stops answering delays the stream or the shutdown by the `uvcvideo` control timeout, beyond the 500 ms of Criterion C9, like the image controls of #537. |
| C10 | Publication is halved (about 15 frames per second at 30). `presence_intent = "double_blink"` accepts at most 100 ms between two judged frames; one lit frame lost, or skipped because judging the one before took longer than 67 ms, makes 133 ms and rejects the burst (fail closed). The limit is not raised; the owner check covers it. |

No Windows Hello, ESS or FAR equivalence is claimed, and this adds no liveness evidence.

## 5. Deviation from ADR 2026-10-13 (AD-3) and IRA28

The epic asked the daemon to refuse to start when the configured USB id differs from the node. The
node is resolved lazily and can change (dock, replug), and a refusal would remove face unlock from
a machine whose other camera works. The write is refused instead (C1), with a warning.
