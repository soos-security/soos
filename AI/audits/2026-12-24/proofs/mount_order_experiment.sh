#!/bin/sh
# F-021 (verifier V-med-A-full): kernel side of the plain-stick mount check, shown with the same
# mount calls as a systemd unit with ReadWritePaths= on a directory that is not a mount point
# (recursive self-bind), inside a private unprivileged user + mount namespace. Nothing outside
# the namespace is mounted or changed; no soos binary, no root.
#   usage: mount_order_experiment.sh <empty scratch directory>
# For each scenario it prints the mountinfo lines of the "stick" (id, parent, device, root) and
# the mnt_id of the descriptor obtained by opening the mount point path, which is what
# crates/hwkey-adapter/src/stick.rs compares (find_mount: first line; check_mount_root: fdinfo).
exec unshare -Urm sh -c '
set -eu
D="$1"
show() { grep " $1 " /proc/self/mountinfo | cut -d" " -f1-4 | sed "s/^/  line (id parent dev root): /"; }
mount -t tmpfs scratch "$D"
echo "P: filesystem mounted BEFORE the recursive self-bind"
mkdir -p "$D/p"; mount -t tmpfs runP "$D/p"; mkdir -p "$D/p/media/u/STICK"
mount -t tmpfs stickP "$D/p/media/u/STICK"
mount --rbind "$D/p/media" "$D/p/media"
show "$D/p/media/u/STICK"
exec 9<"$D/p/media/u/STICK"; echo "  opened path: $(grep mnt_id /proc/self/fdinfo/9)"
echo "Q: filesystem mounted AFTER, propagated from a shared master into a slave copy with the self-bind"
mkdir -p "$D/h"; mount -t tmpfs runH "$D/h"; mount --make-shared "$D/h"; mkdir -p "$D/h/media/u/STICK"
mkdir -p "$D/n"; mount --bind "$D/h" "$D/n"; mount --make-slave "$D/n"
mount --rbind "$D/n/media" "$D/n/media"; mount --make-rshared "$D/n"
mount -t tmpfs stickQ "$D/h/media/u/STICK"
show "$D/n/media/u/STICK"
exec 8<"$D/n/media/u/STICK"; echo "  opened path: $(grep mnt_id /proc/self/fdinfo/8)"
echo "R: control, no self-bind (propagated once)"
mkdir -p "$D/h2"; mount -t tmpfs runH2 "$D/h2"; mount --make-shared "$D/h2"; mkdir -p "$D/h2/media/u/STICK"
mkdir -p "$D/n2"; mount --bind "$D/h2" "$D/n2"; mount --make-slave "$D/n2"
mount -t tmpfs stickR "$D/h2/media/u/STICK"
show "$D/n2/media/u/STICK"
exec 7<"$D/n2/media/u/STICK"; echo "  opened path: $(grep mnt_id /proc/self/fdinfo/7)"
' sh "$1"
