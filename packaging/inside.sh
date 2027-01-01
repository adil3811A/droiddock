#!/bin/bash
# The part of try-on.sh that runs on the other system.
set -euo pipefail
image=$(ls /builds/*.AppImage)
export APPIMAGE_EXTRACT_AND_RUN=1 NO_AT_BRIDGE=1 ANDROID_ADB_SERVER_PORT=5799 HOME=/tmp/home
mkdir -p "$HOME"
. /etc/os-release
echo "== $PRETTY_NAME"

# Without the web view it has to say how to get it.
if "$image" > /tmp/missing 2>&1; then echo "It should have said what is missing"; exit 1; fi
cat /tmp/missing
install=$(grep -oE '(apt|dnf|pacman|zypper) (install|-S|in).*' /tmp/missing)
test -n "$install"

case " $ID ${ID_LIKE:-} " in
  *suse*)
    zypper -n --gpg-auto-import-keys refresh > /dev/null
    zypper -n install ${install#zypper install } xorg-x11-server-Xvfb xdotool ImageMagick dbus-1-daemon procps dejavu-fonts ${WHY:+gdb}
    ;;
  *" fedora "*)
    dnf install -y ${install#dnf install } xorg-x11-server-Xvfb xdotool ImageMagick dbus-daemon procps-ng dejavu-sans-fonts ${WHY:+gdb}
    ;;
  *" arch "*)
    pacman -Syu --noconfirm ${install#pacman -S } xorg-server-xvfb xdotool imagemagick dbus procps-ng ttf-dejavu
    ;;
  *)
    apt-get update -qq
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq ${install#apt install } xvfb xdotool imagemagick dbus procps fonts-dejavu-core ${WHY:+gdb}
    ;;
esac > /tmp/installed 2>&1 || { tail -30 /tmp/installed; exit 1; }

/builds/fake-device 5799 /builds/screen.ivf 540x1200 30 &
sleep 1
"$image" devices | tee /tmp/devices
grep -q "Office phone\|SM-\|R58M" /tmp/devices

echo "Video players: $(ls /usr/lib/*/gstreamer-1.0/ /usr/lib64/gstreamer-1.0/ /usr/lib/gstreamer-1.0/ 2> /dev/null | grep -E 'libav|vpx|openh264|videoparsers' | tr '\n' ' ')"

# Opens DroidDock, goes to the phone's tab and takes a picture.
cat > /tmp/look.sh <<'END'
picture=$1; shift
"$@" &
for _ in $(seq 100); do
  xdotool search --onlyvisible --name '^DroidDock$' > /dev/null 2>&1 && break
  sleep 0.3
done
sleep 4
if test -n "${WHY:-}"; then
  web=$(pgrep WebKitWebProces | head -1)
  gdb -p "$web" -batch -ex 'set debuginfod enabled off' -ex 'handle SIGPIPE nostop noprint' -ex continue -ex 'bt 40' -ex 'info threads' > /tmp/why 2>&1 &
  sleep 15
fi
xdotool mousemove 185 24 click 1
sleep 8
import -window root "$picture"
test -z "${WHY:-}" || { sleep 15; grep -vE '^\[(New|Thread)' /tmp/why | cut -c1-220 | tail -90; }
pkill -x droiddock || true
END
look() {
  Xvfb :7 -screen 0 1200x800x24 > /dev/null 2>&1 &
  display=$!
  sleep 1
  DISPLAY=:7 dbus-run-session -- bash /tmp/look.sh "$@" > /tmp/errors 2>&1 || true
  kill "$display"; wait "$display" 2> /dev/null || true
  test -s "$1" || { cat /tmp/errors; exit 1; }
  test -z "${WHY:-}" || cat /tmp/errors
}
look /out/screen.png "$image"
test -z "${WHY:-}" || exit 0

case " $ID ${ID_LIKE:-} " in
  *suse*) zypper -n --no-gpg-checks install /builds/*.rpm ;;
  *" fedora "*) dnf install -y /builds/*.rpm ;;
  *" arch "*) exit 0 ;;
  *) apt-get install -y -qq /builds/*.deb ;;
esac > /tmp/installed 2>&1 || { tail -30 /tmp/installed; exit 1; }
droiddock devices
look /out/package.png droiddock
