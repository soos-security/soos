// Parser of one `soos-lockstatus --watch --remote-view --alarm --eyes` line. TDD red stub.

export function parseFeedLine(text) {
  void text;
  return { state: "scanning", remoteView: true, alarm: true, eyes: 200 };
}
