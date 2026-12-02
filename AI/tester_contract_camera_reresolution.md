# Tester Contract: Fail Safe After a Camera Re-Resolution at Runtime

Security review 2026-11-10 batch 14 (GitHub #491; findings #502, #537, #633, #538), branch
`fix/camera-reresolution`. Spec: `AI/architect_spec_camera_reresolution.md`. Every test below was
written before the implementation and failed on the base commit `ee96b13` (missing API:
`image_controls`, `resolve_camera_device_matching`, `CameraManager::identity_changes`,
`DevicePathResolver::resolve_for`, `camera_trust`, `AutoCameraResolver`,
`SkipReason::CameraTrustSuspended`, `ScanOutcome::CameraChanged`, `rgb_is_achromatic`,
`PadInputModality::for_frame_content`).

| ID | Test | Finding | Contract |
|---|---|---|---|
| CRR1 | `soos-camera-v4l::camera_reresolution_tests::{test_crr1_pinned_infrared_never_falls_back_to_rgb_or_unknown,test_crr1_pinned_type_is_resolved_through_its_alias}` | #502 | The matching resolution returns only a node of the pinned type (alias first), never the `Unknown`/first fallback |
| CRR2 | `soos-camera-v4l` `v4l_impl::supervisor_tests::test_crr2_reresolution_to_another_sensor_type_never_streams` | #502 | After an IR node was accepted, a re-resolved RGB node is refused before streaming (`UnsupportedDevice`), the camera stays not ready, one identity change |
| CRR3 | `...::test_crr3_resolver_is_asked_with_the_pinned_sensor_type` | #502 | The resolver is asked with no pin before any accepted node and with the accepted sensor type afterwards; the first adoption is not a change |
| CRR4 | `...::test_crr4_switch_after_an_accepted_node_counts_one_identity_change` | #502 | A switch after an accepted node counts one identity change |
| CRR5 | `...::test_crr5_reopen_with_another_bus_info_counts_an_identity_change` | #538 | The same path answered on another bus is a change; the same bus is not |
| CRR6 | `...::{test_crr6_tampered_controls_are_restored_before_the_stream,test_crr6_controls_that_cannot_be_restored_refuse_to_stream}`, `camera_reresolution_tests::{test_crr6_snapshot_keeps_pinned_ids_once_in_order,test_crr6_changed_controls_reports_baseline_values_of_common_ids}` | #537 | Controls are pinned at the first accepted open, restored (auto modes first) before the next stream, and a control that cannot be restored refuses to stream (`Io`) |
| CRR7 | `camera_reresolution_tests::test_crr7_identity_changes_defaults_to_zero` | #491 | Managers that cannot tell report 0 |
| CRR8 | `soos-daemon::camera_trust_tests::test_crr8_a_camera_change_suspends_every_uid` | #491 | A counter increase suspends every UID once; never re-armed by a lower counter |
| CRR9 | `...::{test_crr9_unlock_after_the_change_rearms_only_that_uid,test_crr9_no_rearm_without_a_transition_but_a_new_login_rearms,test_crr9_inactive_locked_session_counts_once_bound}` | #491 | Re-arm per UID only after an unlock observed after the change (locked then unlocked, or a new login); no transition, no re-arm |
| CRR10 | `...::test_crr10_trusted_state_ignores_snapshots_and_uids_are_bounded` | #491 | Snapshots are ignored while trusted; re-armed UIDs are bounded (`MAX_CAMERA_TRUST_UIDS`) |
| CRR11 | `...::test_crr11_rearm_tick_polls_logind_only_while_suspended` | #491 | No D-Bus while trusted; re-arm after an unlock; a logind failure never re-arms |
| CRR12 | `...::test_crr12_suspended_uid_is_refused_without_attempt_or_capture` | #491 | `Unavailable / CameraUnavailable`, no attempt, no wake, no inference; `Allow` again after the re-arm |
| CRR13 | `...::test_crr13_camera_change_during_the_consensus_never_allows` | #491 | A change during the consensus turns `Allow` into `Unavailable / CameraUnavailable` |
| CRR14 | `...::test_crr14_presence_skips_a_suspended_owner` | #491 | `SkipReason::CameraTrustSuspended`, no attempt, no wake, no unlock |
| CRR15 | `...::test_crr15_presence_camera_change_during_the_scan_never_unlocks` | #491 | `ScanOutcome::CameraChanged`, no unlock call |
| CRR16 | `...::test_crr16_daemon_resolver_never_falls_back_once_pinned` | #502 | `AutoCameraResolver`: unpinned selection unchanged, pinned selection never another type |
| CRR17 | `soos-vision::content_modality_tests::{test_crr17_neutral_chroma_yuyv_from_rgb_node_runs_the_ir_gate,test_crr17_near_neutral_chroma_yuyv_uses_the_ir_threshold,test_crr17_colour_yuyv_keeps_the_colour_path}` | #633 | Neutral-chroma YUYV (within ±2) from an `Rgb`/`Unknown` node takes the IR gate and threshold; colour YUYV keeps the colour path |
| CRR18 | `...::{test_crr18_greyscale_mjpeg_is_monochrome_and_colour_mjpeg_is_not,test_crr18_nv12_follows_its_chroma,test_crr18_rgb24_infrared_and_grey_keep_their_rules}` | #633 | L8 MJPEG and neutral NV12 are monochrome; `Rgb24`, `Infrared` and `Grey` keep their rules |
| CRR19 | `...::test_crr19_rgb_is_achromatic_rules` | #633 | Inclusive tolerance, any chromatic sample decides, malformed buffers are never achromatic, bounded sampling |

Existing tests kept unchanged in their assertions: CCB1–CCB9, GCV, IGF (`v4l_impl::supervisor_tests`;
the fake gains `bus_info`, control storage and a write log, setup only),
`ir_pad_policy_tests::test_rgb_frame_keeps_rgb_threshold_and_skips_ir_gate`,
`ir_sensor_policy_tests`, `camera_health_tests` (resolver signature unchanged).
