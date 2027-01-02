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
    # Its server refuses files for a while when it is being updated.
    for wait in 20 60 120 0; do
      zypper -n --gpg-auto-import-keys refresh > /tmp/refreshed 2>&1 && ! grep -q "is invalid" /tmp/refreshed && break
      cat /tmp/refreshed
      sleep "$wait"
    done
    zypper -n install ${install#zypper install } xorg-x11-server-Xvfb xdotool ImageMagick dbus-1-daemon procps dejavu-fonts
    ;;
  *" fedora "*)
    # Leaves a server that hardly answers for the next one.
    dnf install -y --setopt=minrate=200k --setopt=timeout=15 --setopt=max_parallel_downloads=10 ${install#dnf install } xorg-x11-server-Xvfb xdotool ImageMagick dbus-daemon procps-ng dejavu-sans-fonts
    ;;
  *" arch "*)
    pacman -Syu --noconfirm ${install#pacman -S } xorg-server-xvfb xdotool imagemagick dbus procps-ng ttf-dejavu
    ;;
  *)
    apt-get update -qq
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq ${install#apt install } xvfb xdotool imagemagick dbus procps fonts-dejavu-core
    ;;
esac > /tmp/installed 2>&1 || { tail -30 /tmp/installed; exit 1; }

# The pretend phone sends H.264 to those who can play it, and VP8 to others.
phone() {
  /builds/fake-device 5799 "$1" 540x1200 30 "${@:2}" >> /tmp/phone 2>&1 &
  phone=$!
  sleep 1
}
phone /builds/screen.h264 /builds/screen.ivf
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
xdotool mousemove 185 24 click 1
sleep 8
import -window root "$picture"
pkill -x droiddock || true
END
look() {
  Xvfb :7 -screen 0 1200x800x24 > /dev/null 2>&1 &
  display=$!
  sleep 1
  DISPLAY=:7 dbus-run-session -- bash /tmp/look.sh "$@" > /tmp/errors 2>&1 || true
  kill "$display"; wait "$display" 2> /dev/null || true
  test -s "$1" || { cat /tmp/errors; exit 1; }
}
look /out/h264.png "$image"
cat /tmp/phone
if ls /usr/lib*/gstreamer-1.0/*openh264* /usr/lib*/gstreamer-1.0/*libav* /usr/lib/*/gstreamer-1.0/*libav* > /dev/null 2>&1 &&
  test "$(grep 'sends its screen' /tmp/phone | tail -1 | grep -c h264)" = 0; then
  echo "This system can play H.264, and DroidDock did not use it"
  exit 1
fi

# Then a phone that can only send VP8.
kill "$phone"; wait "$phone" 2> /dev/null || true
phone /builds/screen.ivf

# From here on the terminal command is switched on, as in the settings. Its
# folder comes first, as on Fedora, so a menu can find it before the program.
terminal_command() {
  mkdir -p "$HOME/.local/bin"
  printf "#!/bin/sh\n# Added by DroidDock\nexec '%s' command \"\$@\"\n" "$1" > "$HOME/.local/bin/droiddock"
  chmod +x "$HOME/.local/bin/droiddock"
}
export PATH="$HOME/.local/bin:$PATH"
terminal_command "$image"
look /out/vp8.png droiddock
case " $ID ${ID_LIKE:-} " in
  *suse*) zypper -n --no-gpg-checks install /builds/*.rpm ;;
  *" fedora "*) dnf install -y /builds/*.rpm ;;
  *" arch "*) exit 0 ;;
  *) apt-get install -y -qq /builds/*.deb ;;
esac > /tmp/installed 2>&1 || { tail -30 /tmp/installed; exit 1; }
terminal_command /usr/bin/droiddock
droiddock devices
# Started the way the menu does it.
entry=$(ls /usr/share/applications/*roid*ock.desktop)
cat "$entry"
look /out/package.png sh -c "$(sed -n 's/^Exec=//p' "$entry")"
