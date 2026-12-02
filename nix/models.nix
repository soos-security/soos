# The attested models of models/manifest.toml as fixed-output derivations: the
# same pinned URLs and the same SHA-256 digests, enforced here by Nix instead of
# scripts/download_models.sh. The output directory holds exactly what the daemon
# expects in /var/lib/soos/models (the three model files plus manifest.toml);
# the NixOS module copies it there before each daemon start.
{ fetchurl, runCommand }:

let
  # Same source of truth as the daemon's attestation check: the manifest the
  # output ships, never a second copy of its version.
  manifestVersion =
    (builtins.fromTOML (builtins.readFile ../models/manifest.toml)).manifest.version;
  scrfd_500m_kps = fetchurl {
    url = "https://huggingface.co/ykk648/face_lib/resolve/10005fec5e0fec7c186e3b96318f00b4807fc70b/face_detect/scrfd_onnx/scrfd_500m_bnkps.onnx";
    sha256 = "a3562ef62592bf387f6ef19151282ac127518e51c77696e62e0661bee95ba1ad";
  };
  sface_2021dec = fetchurl {
    url = "https://huggingface.co/opencv/face_recognition_sface/resolve/3d7082438a6e4551e840c9b2bb60b71e8da4b524/face_recognition_sface_2021dec.onnx";
    sha256 = "0ba9fbfa01b5270c96627c4ef784da859931e02f04419c829e83484087c34e79";
  };
  minifasnet_v2_pad = fetchurl {
    url = "https://github.com/QingHeYang/Silent-Face-Anti-Spoofing-onnx/raw/584d4421d7ac42c59e640796f46e886b0095367a/onnx/2.7_80x80_MiniFASNetV2.onnx";
    sha256 = "0cbe5caec95c31de9d2ef845cb85407d76aecd1b6a2c0e343f7d35306bfbccb8";
  };
in
runCommand "soos-models-${manifestVersion}" { } ''
  install -d "$out"
  install -m644 ${scrfd_500m_kps} "$out/scrfd_500m_kps.onnx"
  install -m644 ${sface_2021dec} "$out/sface_2021dec.onnx"
  install -m644 ${minifasnet_v2_pad} "$out/minifasnet_v2_80x80.onnx"
  install -m644 ${../models/manifest.toml} "$out/manifest.toml"
''
