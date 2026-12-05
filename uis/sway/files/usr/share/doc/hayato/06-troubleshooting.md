# When something is wrong

Start with the report; it is faster than reading logs:

```sh
check-system.sh
journalctl -b -p err --no-pager | tail -50
```

`FAIL` is a regression of something this port already fixed. `WARN` is usually
information (a regulatory domain, a battery gauge that reports "unknown"). Keep
the whole output when you ask for help: it contains the kernel, the firmware
state, the partitions, the session and the package check in one file.

## No sound, or a "Dummy Output" sink

The MT8192 sound card (`mt8192_mt6359_rt1015p_rt5682`) only works after its
**UCM boot sequence** has run: it connects the front-end and back-end DAIs, and
alsa-lib never runs it by itself. `alsactl restore` does, from udev on card
insert. Check:

```sh
pactl list cards short        # the card must show profile HiFi
wpctl status                  # a "Built-in Audio Speaker" sink, not "Dummy Output"
sudo alsactl restore          # run the boot sequence by hand
```

If the card is there but the profile is off, something removed `alsa-utils` or
`alsa-ucm-conf`; `apt install` them back.

If `sudo alsactl restore` cannot even take its lock - `Failed to open
/run/lock/...: No such file or directory`, or `/run/lock` is simply absent -
then look at the root directory before anything else:

```sh
stat -c '%a %U:%G' / /etc /usr     # 755 root:root, on every one of them
ls -ld /run/lock                   # systemd-tmpfiles-setup creates it at boot
```

A `/` that belongs to somebody other than root makes `systemd-tmpfiles-setup`
exit 73, and nothing under `/run` is created after that, so `alsactl` has no
lock to take, the UCM boot sequence never runs and WirePlumber falls back to
*Dummy Output*. The usual cause is an overlay copied with `rsync -a <tree>/ /`,
which applies the *source directory's* owner and mode to `/` itself (`cp -a
<tree>/. /` copies the entries instead and leaves `/` alone; the build stages a
copy, `chown -R root:root` **that** copy, and then copies its entries into `/`).
Because Linux clears the setuid bit on every file a `chown` touches, that walk
also leaves `sudo` and `su` present and unable to escalate - `check-system.sh`
reports both, and the repair from the rescue card is
`~/restore-permissions.sh` rather than another recursive `chown`.

**ALSA-only programs** (aplay without `-D`, emulators, some Java games) need
`pipewire-alsa`; without it they fail with *audio open error: No such file or
directory* while everything else works.

## Wi-Fi

```sh
nmcli device wifi list
nmtui                     # the full editor
```

`country 00` (world regulatory domain) is normal until NetworkManager or the
access point sets one; it is not a failure. A saved profile that never connects
is usually bound to an interface name (`interface-name=wlan0`) - the profiles
this image imports have that line stripped on purpose.

## Is the network up?

The three commands every answer starts with are installed (`iproute2` and
`iputils-ping` are in the base list; Debian's base system does not pull them in):

```sh
ip -br addr                     # the interface and its address
ip route                        # the default gateway
ping -c3 1.1.1.1                # the link and the gateway, without DNS
ping -c3 deb.debian.org         # DNS and the internet
ss -tunlp                       # what is listening, and on which port
```

`ping` answering "Destination Host Unreachable" is the local link; the first
`ping` working and the second failing is DNS (next section). `ss -tunlp` is also
how to confirm that `ssh` is listening on port 22 (see `05-system.md` § *Remote
login*).

## DNS: what a name resolves to

The resolver is NetworkManager's (`/etc/resolv.conf` is written from the active
connection), so **there is no `resolvectl`** here: systemd-resolved is not
installed and asking it answers *command not found*, which is not a fault. The
two questions, and the tools that answer them:

```sh
dig example.com +short          # what the current server answers (bind9-dnsutils)
dig @1.1.1.1 example.com        # what a specific server answers
nmcli -f ipv4.dns,ipv4.ignore-auto-dns connection show "$(nmcli -g GENERAL.CONNECTION device show wlp1s0)"
```

The DNS menu (`Alt+Space` → **DNS**) writes the first two properties and brings
the connection back up; the profile holds the same values afterwards, so reading
them back is the check, not `resolv.conf` (which is regenerated).

## Bluetooth

```sh
bluetoothctl show         # Powered: yes
btmgmt info
```

The controller (`hci0`) is attached to `serial0-0` and needs its RTL8822CS
firmware; if `bluetoothctl show` says *Powered: no*, check
`journalctl -u bluetooth` and that the `bluez` package is installed.

Gamepads (such as DualShock 4, **PS + Share** to enter pairing mode) require a
cryptographic bond under BlueZ 5.8x (`ClassicBondedOnly=true`). `hayato-bluetooth`
temporarily enables `pairable on` (`bondable` in `btmgmt info`), clears stale
unbonded entries, pairs with `--agent NoInputNoOutput`, trusts, and connects
before restoring `pairable off`. If a controller was previously half-paired,
picking it again in **Bluetooth** clears the stale entry automatically.

## The camera shows nothing, or an app cannot find it

**Check the device first, the program second.**

```sh
lsusb | grep -i cam                        # 0408:30d5 ... UVC WebCam
sudo dmesg | grep -i uvc                   # uvcvideo: Found UVC 1.10 device ...
ffmpeg -f v4l2 -i /dev/video0 -frames:v 1 /tmp/cam.png
```

If that PNG is a picture of what is in front of the tablet, the camera and its
driver are fine and the problem is whatever is displaying it. `ffmpeg -f v4l2
-list_formats all -i /dev/video0` shows what the device offers (MJPEG and YUYV,
1280x720 down to 160x120 here).

**The Camera row opens nothing.** guvcview is missing (`sudo apt install
guvcview`, 4.7 MB with its libraries) or `~/.config/bin/hayato-camera` lost its
executable bit (`chmod 755`). `check-system.sh` FAILs on both, on a `/dev/video*`
node that no `uvcvideo` is bound to, and on the launcher entry or its icon.

**The window is open and everything is black.** Light, then exposure: the
**Image Controls** window has brightness, gain and exposure, and auto exposure
needs a second or two after the window appears, so the first frame is darker than
the second. If the `ffmpeg` frame above is bright and the window is not, move the
exposure slider; if the frame is dark too, the room is dark.

**There is no `/dev/video0` at all.** The camera is on the internal USB hub at
`1-1.4`. `lsusb` listing it while `/dev/video*` stays empty means the module did
not bind: `sudo modprobe uvcvideo`, then `sudo dmesg | tail`. `check-system.sh`
prints `FAIL uvcvideo is loaded but no /dev/video* node is bound to it` in
exactly that state. A node that exists but answers `Permission denied` means
your user is not in the `video` group: `id`, then `sudo usermod -aG video $USER`
and log in again.

**Nothing can use the camera while something else does.** The device opens
exclusively: a second program gets a black preview or an error, which looks like
"the camera stopped working" until the first one is closed - the guvcview window
(**Alt+Q**), or the browser tab that holds it.

**A Flatpak application sees no camera.** It asks
`org.freedesktop.portal.Camera`, and this image has no portal backend for it -
the journal says *The camera portal requires an access impl* once per session.
Native programs (guvcview, Chromium, `ffmpeg`) read the device directly and are
not affected. `04-software.md` states the limit; the portal is not going to
appear by itself.

## The screen stays black after a kernel update

The firmware boots `p1`, not `/boot`. If the machine comes back to the firmware
menu, or boots the old kernel, the kernel partition was not rewritten:

```sh
CONFIRM=yes /usr/libexec/hayato/install-kpart.sh
```

To see the boot messages on Hayato (they are quiet by default), either build a
verbose kpart on the build host or rebuild and install one on the device:

```sh
KERNEL_CMDLINE_OVERRIDE="console=tty0 ignore_loglevel loglevel=7" \
  sudo -E ~/Dev/Hayato/core/scripts/make-kpart.sh
```

Never append a bare `debug`: initramfs-tools then sends its own output to a file
inside the initramfs, and the messages that explain a failure never reach the
screen.

## The external monitor shows no signal

The bridge, the connector and the mode can all be right and the panel still
show its no-signal pattern - the lanes are routed by the chip's Type-C
crosspoint, which the kernel does not set on its own (see § *An external
monitor* in `04-software.md`). In order:

* `cat /sys/class/drm/card1-DP-1/status` says `connected` and
  `wc -c < /sys/class/drm/card1-DP-1/edid` says 256: the monitor is answering
  EDID and the fault is the crosspoint, not the cable.
* Which port has it: `ls -d /sys/class/typec/*-partner`, and the port's own
  displayport alt mode says `active`. Then read the two registers - `0x21` is
  the left port, `0x12` the right one:
  ```sh
  sudo i2cget -f -y 7 0x2c 0xb4
  ```
  If it names the other port, the udev rule did not run: write it by hand with
  the helper (`sudo /usr/local/sbin/hayato-dp-mux port1-partner.0`) and replug,
  because the chip only trains the link when it sees a sink.
* `journalctl -t hayato-dp-mux` names the reason when the write itself failed -
  normally `i2c-tools` missing (`sudo apt install i2c-tools`), or no
  `/usr/local/sbin/hayato-dp-mux` at all.
* A black external display after a resume is the same crosspoint, reset: the
  bridge re-initialises and comes back on its power-on default (the left port).
  The session's `after-resume` hook normally puts it back within a second or two
  - `journalctl -t hayato-dp-resume` has one line saying so. If it did not, run
  the same sequence by hand, or replug the cable (the udev rule then runs):
  ```sh
  /usr/local/bin/hayato-dp-resume
  ```
* The monitor is on the wrong side, or the side you chose is not there after a
  login: the arrangement lives in `~/.config/sway/config.d/40-display.conf`,
  written by Settings → Display arrangement. `sway -C -c
  ~/.config/sway/config` validates it; deleting it returns to sway's default
  (on the right). A monitor that is on during the session but not at the next
  login is normal - the file only positions the monitor, and it is applied when
  the output appears.
* **Nothing on either screen**: the panel was turned off by "Only the monitor"
  and then the monitor stopped answering (the cable came out, or it lost the
  link to the crosspoint). **`Alt+Ctrl+Shift+D`** turns the panel back on - it
  runs `~/.config/bin/hayato-display --panel-on`, a sway command with no menu
  involved, which matters because a menu cannot be drawn with every output off.
  When a screen can still draw, `Alt+O` → **Display arrangement** has the
  same row, **Bring the internal panel back**, even with no monitor plugged in.
  Blind, over ssh, the command is `swaymsg output eDP-1 enable` (or `DSI-1` on MT8183 tablets). A reboot clears
  it too, because the choice is never written to the saved arrangement.

Neither the night light nor the screen's brightness reaches it: the external
CRTC has no gamma table and the panel's own backlight is the monitor's.

## The launcher opens empty, or shows an error dialog

* The launcher (`Alt+D` / Search key), window switcher (`Alt+Tab`), and command
  runner (`Alt+Shift+D`) are `hayato menu apps|window|run` (`hayato-apps`,
  `hayato-window`, `hayato-run`), drawn in a floating `foot` window. An empty
  applications list means `/usr/share/applications` has no visible entries.
* Every row of the root menu is a native subcommand or symlink to
  `/usr/bin/hayato`, and a missing entry is a row that silently does nothing.
  `check-system.sh` fails for each one.
* **A hole where an icon should be.** The launcher draws application *images*,
  and the session's own entries take theirs from the small **Hayato** theme
  (`/usr/share/icons/Hayato`, 48x48 PNGs rendered from the icon fonts). If the
  theme is missing, rebuild it with `sudo ~/Dev/Hayato/desktop/scripts/make-icons.sh` - it
  needs ImageMagick - or reinstall the image. An application you installed that
  shows no icon is a packaging problem of that application, not this one.

## The manual opens a window that closes at once

`Learn` runs `glow -p <page>` in foot, and glow exits immediately when its style
is missing or unparsable. The style is named by **absolute path** in
`~/.config/glow/glow.yml` (a bare name is looked up among glow's built-ins), and
the file it points at is `~/.config/glow/tokyo-night.json`. To see the error:

```sh
glow /usr/share/doc/hayato/01-welcome.md    # the message names the problem
```

## A file does not open, or opens in the wrong place

The file browser picks the program by what the file is: text goes to `bat`, a
document (PDF, DjVu, a comic) to **papers**, a picture to **imv** (or `chafa`,
drawn in a foot window, when imv cannot get a graphics context), a video to
**mpv**, and an EPUB, a `.deb` or anything else to **chromium**; `xdg-open`
is a two-dozen-line shim that sends a URL to the browser and a path to the same
rules. If a file only produces a notification, the program is gone:

```sh
command -v chromium papers imv mpv chafa bat
```

A video that opens in Chromium instead of mpv means mpv is missing; a document
that opens in the browser means `papers` is; a picture that opens in the browser
means both `imv` and `chafa` are.

## A screen reader finds nothing

The image does not ship the accessibility bus (`at-spi2-core`), so the session
sets `NO_AT_BRIDGE=1` and `GTK_A11Y=none` to keep GTK windows from logging a bus
error each time they open. Install the bus with `sudo apt install
at-spi2-core` (and your screen reader, for example `orca`) and log in again: the
two variables are set only while the bus launcher is missing, so the bridge
comes back by itself.

## A GTK4 window is white

`papers` is GTK4/libadwaita, which does not read `~/.config/gtk-3.0/` at all: it
asks the **settings portal** for the desktop's colour scheme, and this image runs
no Settings portal (the only backend is the wlr one, for screenshots and screen
casting). With no answer libadwaita uses its light default, so the document
reader was a white window in a dark session. The fix is the pair of files
`~/.config/gtk-4.0/settings.ini` (the dark preference) and
`~/.config/gtk-4.0/gtk.css` (the tokyo-night named colours); `check-system.sh`
reports both. The other answer would be `xdg-desktop-portal-gtk`, a resident
daemon this port does not carry for one boolean.

**"Print" says it cannot find a print service**: the image ships no `cups` - it
is a system service, not a viewer. `sudo apt install cups` and add a queue once if
you print.

## The bar shows a spinner that never ends

That card belongs to `~/.config/bin/bar-busy`: one file per running task lives in
`$XDG_RUNTIME_DIR/hayato-busy`, and a task that is killed without `busy end`
leaves one behind. They expire after five minutes on their own; to clear them at
once:

```sh
rm -rf "$XDG_RUNTIME_DIR/hayato-busy"/* && pkill -RTMIN+8 waybar
```

## No notifications

mako owns `org.freedesktop.Notifications`. If it is not running, notifications
disappear with no log line:

```sh
busctl --user list | grep Notifications
pgrep -a mako || exec mako
```

A card **without its picture** is a different fault with no log line either: the
notification arrived, but mako could not resolve the icon name the sender gave
it. mako reads no icon-theme metadata - it walks the roots named by
`icon-path` in `~/.config/mako/config`, which is where the session's own
`/usr/share/icons/Hayato` has to be. `check-system.sh` reports both halves
(`icons=1` and an existing `icon-path`), and the names themselves are rendered by
`desktop/scripts/make-icons.sh` on the build host.

## Icons render as boxes

A terminal reaches fontconfig twice: through the fonts its configuration names,
and through fontconfig's own fallback for a glyph none of them carries (foot does
search it, `foot.ini(5)`). The shipped `~/.config/foot/foot.ini` names `Symbols
Nerd Font Mono` after JetBrains Mono anyway, because the fallback resolves a
glyph from whichever family happens to have it and at **that family's** size: a
symbol font in the list is what keeps eza's icons, fastfetch and the starship
prompt the same size as the text. If you replace the font line, keep a symbol
font in it.

**A window the framework draws** (the `hayato` menus and greeter) shows its
pictures from `Symbols Nerd Font Mono` (`fonts-nerd-symbols`) plus `Font Awesome
6 Free Solid` and `Font Awesome 6 Brands Regular` (`fonts-font-awesome-legacy`),
all listed explicitly in `~/.config/foot/foot.ini`. Every picture name resolves
to a real codepoint, with short ASCII fallbacks (`bt`, `wifi`, `bat`, `kbd`,
`pad`, `=`, `qr`, `crop`) only used when a font table omits them. If a **box**
appears where any picture belongs, check that
`fc-match 'Symbols Nerd Font Mono'` names `SymbolsNerdFontMono-Regular.ttf` and
`fc-match 'Font Awesome 6 Brands Regular'` names `fa-6.7.2-brands-400.ttf`;
`check-system.sh` verifies both the primary SHA256 pin and every codepoint
against the installed fonts, and

```sh
sudo apt install fonts-nerd-symbols fonts-font-awesome-legacy
```

puts it back (log out and in afterwards: a running session keeps the font it
started with).

Emoji are a second, separate font: `fonts-noto-color-emoji` is what draws them,
and without it an inserted emoji is a tofu box in the same way an icon without a
symbol font is. `fc-match emoji` names the font that would be used, and
`check-system.sh` fails when there is none.

**Text in another script** is the same class of box and a different font.
`fonts-noto-core` covers Arabic, Hebrew, Devanagari and Thai; Chinese, Japanese
and Korean are a documented `apt install fonts-noto-cjk` (91 MB, deliberately not
in the image). Ask fontconfig, not the application:

```sh
fc-list :lang=ar               # anything at all = the script has a face
fc-list :lang=ja               # empty = install fonts-noto-cjk
```

`check-system.sh` reports `fc-list :lang=ar` in one line.

## Code blocks in Chromium render as boxes or blank spaces

Web browsers use fontconfig to select fonts for code blocks and web pages. When the
`fonts-nerd-symbols` package is installed, Debian includes a fontconfig rule
(`/etc/fonts/conf.d/10-nerd-font-symbols.conf`) that aggressively binds over 50
monospace families (such as `Liberation Mono`, `Roboto Mono`, `Fira Code`) to
`Symbols Nerd Font` with `binding="same"`. Because `Symbols Nerd Font` is a
symbols-only font with zero Latin alphanumeric characters, web pages specifying
those monospace stacks resolve to a font that cannot render letters or numbers,
producing tofu boxes or blank lines.

Hayato fixes this in three ways:
1. Disables `/etc/fonts/conf.d/10-nerd-font-symbols.conf`. Terminals (`foot`, `kitty`)
   already specify `Symbols Nerd Font Mono` explicitly in their fallback chains, so
   removing this global fontconfig override does not affect terminal symbols.
2. Ships `fonts-liberation`, providing the standard `Liberation Mono`, `Liberation Sans`,
   and `Liberation Serif` metric-compatible fonts expected by web pages.
3. Installs `/etc/fonts/conf.d/46-monospace-aliases.conf` to ensure uninstalled modern
   coding fonts (such as `Fira Code` and `Roboto Mono`) fall back cleanly to `monospace`
   (`DejaVu Sans Mono`) instead of proportional sans fonts.

If an apt upgrade re-creates `10-nerd-font-symbols.conf`, remove it and rebuild the cache:

```sh
sudo rm -f /etc/fonts/conf.d/10-nerd-font-symbols.conf
fc-cache -f
```

## The clipboard history is empty

The list is only as full as the watcher has made it:

```sh
pgrep -fx 'wl-paste --watch cliphist store' || echo 'the watcher is not running'
cliphist list | head
```

The watcher is one line in `etc/sway/config.d/27-clipboard.conf`, so it starts
with the session; a session older than that line has no history. The list also
says so itself when `cliphist` is missing. `Alt+Ctrl+V` → **Clear the history**
empties it, and the database is `~/.cache/cliphist/db`.

## The translation says the engine refused

`Alt+Ctrl+T` asks two free endpoints in order: Google's JSON one, then MyMemory
without a key. The card *No answer from the translator: is the network up?*
means neither answered, which is most often exactly that - `ping -c1 1.1.1.1`
settles it. Nothing is cached, so a translation that failed is not remembered as
failed: press the key again once the network is back.

A title ending in **(MyMemory)** means Google was unreachable and the fallback
answered. MyMemory cannot detect the source language, so it was told it is the
one `fallback_source=` names in `~/.config/hayato/translate.conf`, or the
opposite of the target when that key is absent - a Spanish selection translated
into English is the default guess. A wrong guess gives a wrong translation, and
naming the language fixes it:

```sh
printf 'fallback_source=es\n' >> ~/.config/hayato/translate.conf
```

**Already English** (or whatever the target is) means the detected language was
already the target, so there was nothing to translate; **Settings → Translate**
sets a different one. The whole translation is always on the clipboard
(`wl-paste -n` in a terminal), and when the card was only a preview the read
window has the rest - the card says so by opening it.

The key runs `~/.config/bin/translate` once and exits, so "it stopped working" is
never a daemon to restart. `check-system.sh` reports `curl`, `jq` and `wl-paste`,
SKIPs the network probe when the machine is offline, and FAILs when the binding
or the Settings row has gone missing.

## Tablet mode: no keyboard, or the screen does not turn

Detaching the keyboard is what turns tablet mode on: `cros_ec_buttons` reports
`SW_TABLET_MODE` and sway answers with `bindswitch tablet:on/off` from
`etc/sway/config.d/28-tablet.conf`, which runs `~/.config/bin/tablet-mode`. So
the first question is whether the switch arrived:

```sh
grep -A5 cros_ec_buttons /proc/bus/input/devices   # SW=3: lid + tablet
test -x ~/.config/bin/tablet-mode && echo 'the script is there'
~/.config/bin/tablet-mode status                     # on · screen normal | off
```

The mode can be switched by hand - `Settings` → **Tablet mode**, or
`~/.config/bin/tablet-mode on` - which is what to use when the switch did not
arrive but the screen is folded. If the keyboard comes up and the screen stays
sideways, the accelerometer is the missing half: the poller reads
`/sys/bus/iio/devices/iio:device*/in_accel_*_raw` of the `cros-ec-accel` device,
and `check-system.sh` reports its absence as a FAIL.

**The screen is upside down, or turns the wrong way.** The built-in mapping is
one guess about how the panel's accelerometer is mounted, and units differ.
Hold the card upright in your hands, screen facing you, in tablet mode, and run
`~/.config/bin/tablet-mode calibrate` (or **Settings → Calibrate rotation**, which
is only listed while the mode is on): it reads the sensor there and stores
`normal=<axis><sign>` in `~/.config/hayato/tablet.conf`, one line, and the four
positions are derived from it at once. `~/.config/bin/tablet-mode calibration`
says `calibrated y-` or `default y-`; deleting the file goes back to the built-in
mapping, and `check-system.sh` reports a calibration file that does not parse,
because `orient()` ignores it silently. Calibrating while the device lies flat is
refused on purpose: flat says nothing about which way is up. The four
`transform` values in `orient()` are the mapping itself - see the table at the
top of `~/.config/bin/tablet-mode`.

**The physical keyboard still types in tablet mode.** It should not: the mode
switches the typing keyboards off one identifier at a time, after the on-screen
keyboard has started. `swaymsg -t get_inputs -r` lists them (`cros_ec`, and
keyd's virtual keyboard), and `~/.config/bin/tablet-mode status` says whether the
mode is on. If the keyboard is off and the on-screen one never appeared,
`tablet-mode off` (or folding the keyboard back) restores it, and the reason is
in what wvkbd printed - usually no Wayland session for that process.

**Folding the keyboard back does nothing** (the mode stays on, the on-screen
keyboard stays up). The tablet switch and the volume/power keys are one libinput
device, `cros_ec_buttons`, so a mode that disables every `type:keyboard` device
suspends the switch with the keys and never sees `tablet:off` - that was the
2026-10-22 card. `swaymsg -t get_inputs -r` must list `cros_ec_buttons` as a
`switch` with `"send_events": "enabled"`, tablet mode on or off; the script
leaves every identifier that also appears as a switch alone for exactly this
reason, and `check-system.sh` FAILs when a switch is suspended. To leave the mode
by hand, **Settings → Tablet mode** or `~/.config/bin/tablet-mode off` (the
on-screen keyboard can type it).

Nothing about this runs in laptop mode: one process for the keyboard and one
sleeping for a second at a time for the rotation, both gone when the keyboard is
back in place.



```
warning: foot: 'C' is not a UTF-8 locale, falling back to 'C.UTF-8'
```

The locale is installed but the **session** did not get it. greetd starts the
session with the PAM environment only, so `/etc/pam.d/greetd` needs the two
`pam_env.so` lines that `/etc/pam.d/login` uses (the image ships them; a
hand-built system may not):

```
session	required	pam_env.so readenv=1
session	required	pam_env.so readenv=1 envfile=/etc/default/locale
```

Log out and back in afterwards. `check-system.sh` reports the session locale, so
this is one line in the report rather than a warning you have to notice.

## The volume or brightness keys change the value but show nothing

The overlay is a mako card drawn by `~/.config/bin/osd`: the key runs the helper,
the helper changes the value and sends the notification (icon plus the level as
a bar). Three things remove it, each silently:

* the helper lost its executable bit - `ls -l ~/.config/bin/osd` must show `x`,
  and a rebuild puts the mode back (the image stages files with the mode they
  were committed with);
* a notification daemon is not running - `Alt+Ctrl+N` (notifications) is empty
  and `check-system.sh` says no one owns `org.freedesktop.Notifications`; mako
  starts with the session from `config.d/20-notifications.conf`;
* `~/.config/mako/config` lost `icons=1` or its `progress-color`, in which case
  the card is text only, with no picture and no bar.

The value is still changed either way: `wpctl status` and
`cat /sys/class/backlight/backlight-lcd0/brightness` are the sources.

## The screen turns off while you are watching something

A fullscreen video in Chromium or the reader, and any video in mpv, ask the
compositor to keep the screen awake; the rules are
`/etc/sway/config.d/32-idle-inhibit.conf`. If a film is interrupted:

* it is **not** fullscreen (the Chromium and papers rules apply to a fullscreen
  window; fullscreen it, or turn on the bar's coffee cup);
* the application is running under Xwayland (`--ozone-platform=x11`), where it
  has no Wayland app id and no rule can match it;
* a browser tab playing in the background does not inhibit, by design - the
  page that is not on screen should not hold the machine awake.

The **coffee cup** on the bar is the manual override (accent = kept awake) and
works regardless of what the window is.

## The screen stays lit after the lock

The chain is 150 s idle screen, 300 s lock and **360 s panel off** (DPMS), in
`/etc/sway/config.d/23-hayato-screensaver.conf`. If the lock appears but the
panel stays lit, `swayidle` is the process to ask:

```sh
pgrep -af swayidle
swaymsg -t get_outputs | grep -i power
```

A `timeout 360 'swaymsg "output * power off"'` line that is missing is the whole
fault - the panel is not the compositor's to turn off otherwise. The first input
turns it back on (`resume`), and `after-resume` does the same after a suspend.

## The idle screen ignores the mouse, or the session never locks

Two separate things have to hold, and each fails on its own.

**The wordmark only answered keys.** A terminal forwards the pointer only when
the program inside asks for it, so `hayato-screensaver` turns mouse reporting on
before it reads (`ESC [ ? 1003 h` for all motion, `ESC [ ? 1006 h` for the
encoding) and off again on the way out. Without it, moving the mouse and
clicking do nothing at all while a key still works: motion and clicks are the
terminal's own business (a click starts a text selection). `check-system.sh`
FAILs when the escape is gone. A touchscreen tap counts, because the terminal
turns it into a left click.

**The desktop pointer keeps disappearing after the saver.** Hiding the pointer
while the wordmark is up is a session-wide seat setting, not a property of the
window: `swaymsg seat - hide_cursor 1` tells sway to hide the cursor after the
pointer stops moving (any value under 100 is clamped to **100 ms**, which is why
it vanishes almost at once), and that stays on the seat after the idle screen
closes. The `EXIT` trap in `hayato-screensaver` therefore puts the previous
value back on the way out - read from the merged config, because sway offers no
IPC read for it - and `check-system.sh` FAILs when the restore is gone. The
symptom is exactly "the desktop comes back, then the pointer vanishes as soon as
the mouse rests."

**The chain stopped at the idle screen.** `swayidle` runs with `-w`, which makes
it wait for each timed command to finish before it handles anything else - that
is what holds the machine awake until the lock is drawn, so it cannot simply be
dropped. A 150 s command that stayed in the foreground therefore kept the 300 s
lock, the 360 s panel-off (`resume` included) and `before-sleep` from ever
running: the machine sat at the wordmark, never locked, and a lid close slept
after logind's five-second inhibitor timeout with no lock in front of it.
`hayato-screensaver` now starts its window and returns; `check-system.sh` runs
it against a stub terminal and FAILs when it does not return at once. If the
session never locks, ask

```sh
pgrep -af swayidle
pgrep -x swaylock
```

while the animation is up: no `swaylock` at five minutes is this, not a problem
with the lock.

The **lock** is deliberately pointer-blind: `swaylock` answers motion, buttons
and the wheel with a comment and nothing else, so a mouse that does nothing at
five minutes is not a bug - typing is the unlock.

## The brightness keys do nothing

`brightnessctl` needs write access to `/sys/class/backlight/*/brightness`. The
image ships a udev rule (group `video`, `g+w`); after changing it,
`sudo udevadm control --reload && sudo udevadm trigger`.

**When only one direction does nothing** it is not permission. `brightnessctl`
reads its own arguments as options, so `brightnessctl set -5%` fails with
`invalid option -- '5'` and changes nothing, while `set +5%` works: the down key
raises *could not change the backlight* and the up key behaves. The helper
`~/.config/bin/osd` therefore writes the delta with the sign after the number
(`5%-`, the form `brightnessctl --help` lists), and `check-system.sh` runs it
against a stub to prove both directions pass one.

## The screen is being shared but the viewer shows nothing

The paths in order, because each one fails in its own way:

1. **Is it on?** `hayato-vnc status` answers `off` or
   `localhost:5900 · read-only`. If it says off, Settings → **Share this
   screen**. If the row says *wayvnc is not installed*, that is the package:
   `sudo apt install wayvnc` (a rebuilt image has it).
2. **Did it start?** A failure is a notification quoting wayvnc's last two
   lines, and the log is `$XDG_RUNTIME_DIR/hayato-vnc/wayvnc.log`. The usual
   cause is the port: something else already listens on 5900 —
   `ss -ltnp | grep 5900`. Stop that server, then start this one again.
3. **It only listens on the loopback address**, on purpose. `ss -ltn | grep
   5900` must show `127.0.0.1:5900` and not `0.0.0.0`. If it shows the wildcard,
   the script was edited: that is an unauthenticated desktop on the network, and
   `check-system.sh` reports it as a FAIL.
4. **The tunnel has to be open.** On the other machine:

   ```sh
   ssh -L 5900:127.0.0.1:5900 brunux@hayato
   ```

   and leave that session open while you watch. The viewer connects to
   `localhost:5900` **on your machine** — not to `hayato:5900`, which is closed
   from the network by design. Over a slow link, raise the compression in the
   viewer rather than the frame rate.
5. **You cannot type, click or scroll.** That is `--disable-input`, and it is
   the feature: the viewer looks. To act on this machine, use the ssh session
   you already have open.
6. **The bar's eye is missing while it is shared.** The module is `custom/vnc`
   in `~/.config/waybar/config.jsonc`; force the poll with
   `pkill -RTMIN+8 waybar`. The indicator is a state file being read, so it
   follows `hayato-vnc status`, and a wayvnc started by hand (without the menu)
   has no state file — the failure `check-system.sh` warns about.

There is no audio over VNC, and nothing to configure: the sound stays on this
machine.

## The bar is missing and the shortcuts do nothing

Both live behind one file. `/etc/sway/config` is the file that includes
`/etc/sway/config.d/*`: `20-waybar.conf` starts the bar and `24-keys.conf` binds
every `$mod` key. The compositor (this image's `swayfx`, which provides `sway`)
still starts without it, so the symptom is a desktop with its wallpaper and
nothing else.

The file belongs to the `hayato` package. It did not always: Debian's `sway`
owned it, and installing `swayfx` replaces `sway` (they conflict), which left it
behind as a conffile in `config-files` state. **Cleanup in Settings → Software,
"purge residual configs", then deleted it.** Cleanup now keeps the packages the
session needs, but a file deleted by an older version stays deleted:

```sh
sudo apt install --reinstall hayato
swaymsg reload            # or log out and back in
```

`sway -C -c /etc/sway/config` and `check-system.sh` both report a missing file.

If the file is there and the bar still does not appear, waybar is waiting on the
desktop portal and quitting after about 25 seconds:

```sh
waybar -l debug            # Error calling StartServiceByName for org.freedesktop.portal.Desktop
journalctl --user -u xdg-desktop-portal -n 20
```

The portal needs `WAYLAND_DISPLAY`, and `systemd --user` starts before sway sets
it, so `/etc/sway/config.d/00-session-env.conf` imports it at session start. If
that drop-in is missing, `xdg-desktop-portal` exits with `cannot open display`
and the bar never draws.

## A key does nothing at all

keyd grabs the keyboard, and it reads its configuration only at start:

```sh
sudo keyd.rvaiya reload       # after editing /etc/keyd/default.conf
```

`backspace+escape+enter` makes keyd quit and release the keyboard if a mapping
goes wrong, which is the way back to a working top row.

## The red bar says "There are errors in your config file"

That bar is sway's, and **Toggle details** in it prints the file, the line and
what it did not understand. Two things cause it here:

* **a real syntax error** in `~/.config/sway/config`, in
  `~/.config/sway/config.d/*.conf` or in `/etc/sway/config.d/*`. The same check
  without a running session is
  `sway -C -c ~/.config/sway/config`, which prints `Error on line N ...`.
* **the same gesture defined twice**, once in a system drop-in and once in your
  own. A repeated `bindsym` is a silent override; a repeated `bindgesture` is
  not, and it is counted as an error on `swaymsg reload` while `sway -C` and a
  fresh start both accept the very same files - so the swipe still works and the
  bar is the whole symptom. Measured with the three-finger bindings in
  `/etc/sway/config.d/22-workspace-gestures.conf`: a diagnostic copy of
  `swipe:3:up` in `~/.config/sway/config.d/` raised the bar on every reload.

Delete the duplicate from your drop-in and edit the system file instead, then:

```sh
swaymsg reload
```

`check-system.sh` warns when a user drop-in repeats a system `bindgesture`.

## The three-finger swipes do nothing up or down

That is the design in every window that is not a browser: the binding carries
sway's own filter, `[app_id="(?i)^(chromium|firefox|librewolf)" con_id="__focused__"]`, so the
compositor checks the focused window and starts nothing otherwise. In foot, in
an editor, on the desktop - nothing happens, and nothing is supposed to.

Inside Chromium it should still move a tab. If it does not:

```sh
command -v wtype
swaymsg -t get_tree | jq -r '.. | objects | select(.focused==true) | .app_id'
```

`wtype` is the package of that name (`check-desktop.sh` FAILs when it is gone).
The second line names the focused window's Wayland app id; it must be
`chromium`. A Chromium instance started under Xwayland (`--ozone-platform=x11`)
has no Wayland app id and gets no gesture - keep `/etc/chromium.d/hayato`
(`--ozone-platform-hint=auto`).

To let the gesture work in more applications, widen that one regex in
`/etc/sway/config.d/22-workspace-gestures.conf` instead of adding a second
binding (`(?i)^(chromium|firefox|librewolf|code)` and so on), then `swaymsg reload`: two
`bindgesture` lines for the same swipe are the duplicate that raises the red
bar above.

## A plugged USB drive does not mount

A stick mounts itself when it is plugged in: udev starts
`hayato-automount@<partition>.service`, `/usr/local/sbin/hayato-automount` mounts
it through `udisksctl` **as you** and raises a notification with the path. When
nothing happens, the two commands that say which link broke are:

```sh
systemctl status 'hayato-automount@*'
journalctl -b -u 'hayato-automount@*'
```

* **No unit ran at all.** `udevadm monitor --udev --subsystem-match=block` while
  plugging shows the `add` events; no `hayato-automount@` behind them means the
  rule is missing (`/etc/udev/rules.d/90-hayato-automount.rules`) or udev has not
  re-read the rules (`sudo udevadm control --reload`).
* **The unit ran and printed nothing.** That is the helper deciding the device is
  not its business: not a USB disk, no filesystem (swap, LUKS, RAID, an LVM
  member), already mounted, or a disk this system came from. It exits 0 in every
  one of those cases - none of them is an error, and a second mount of the root
  filesystem is exactly what it is there to prevent.
* **`could not mount ...: Not authorized`.** The polkit rule
  (`/etc/polkit-1/rules.d/49-hayato-automount.rules`) grants the mount to the
  `plugdev` group, because a caller with no session is `auth_admin` and never
  `allow_active` - udisksd cannot ask "is this user active?" about a process that
  has no session. `id -nG` must list `plugdev`; if it does not, the account was
  created without it and `sudo usermod -aG plugdev "$USER"` fixes a running
  system (log out and back in for the session to see it). `systemctl is-active
  polkit` must say `active`.
* **The notification says `(read-only)`.** The filesystem is dirty and udisks
  mounted it read-only instead of refusing it. Unplug it, `sudo fsck.vfat -a
  /dev/sdX1` (or `fsck.exfat`), plug it back in.
* **The switch is off.** Settings → *Auto-mount USB drives*, or `enabled=no` in
  `~/.config/hayato/automount.conf`. With it off the stick waits as a **Mount**
  row in Places, which is what this image did before the feature.
* **The stick was already in when the machine booted.** udev's `add` fires at
  boot, before anyone is logged in, so the helper has no account to mount for and
  does nothing - the same rule that keeps it away from the root filesystem.
  Unplug it and plug it back in, or pick the **Mount** row in Places.
* **`udisksctl mount -b /dev/sdX1` works by hand but the plug does not.**
  `systemctl status udisks2` should be *inactive (dead)* until something asks (it
  is D-Bus activated); a `udisks2` that is `failed` is the one state where the
  helper's five-second retry runs out, and `journalctl -u udisks2` has udisksd's
  own reason.

An SD card in the internal slot does **not** mount itself, and that is on
purpose: the rule matches the USB transport only, because that slot holds the
card this machine boots and rescues from. It is a **Mount** row in Places.

## Auxiliary swap or Format a disk says the tools are missing

The menu answered `Missing: parted mkswap swapon swapoff blkid` while every one of
them was installed. The reason is the session's `PATH`: greetd starts sway with
the PAM environment, and Debian keeps `/usr/sbin` and `/sbin` for root, so a
`command -v` inside a menu found none of them. The `hayato` binary ensures
`/usr/sbin:/sbin` and `~/.config/bin` are appended to PATH at startup, so every
command and system tool resolves consistently regardless of how greetd launches.

`check-system.sh` verifies tool resolution in a session-shaped `PATH`.

## Hibernation refuses, or comes back to a fresh session

`sway-hibernate` (power menu, `Alt+Escape` → **Hibernate**) refuses with a card
that names the one condition it is missing, and `~/.config/bin/sway-hibernate
--status` prints all of them at once, without hibernating:

```sh
kernel=yes
swap=/dev/mmcblk1p1
swap_kb=8388604
need_kb=1558696
resume=no
resume_broken=no
hibernate=no
```

* **`swap` is empty** - there is no swap on disk, only zram, and compressed RAM
  cannot hold a resume image. Places → **Auxiliary swap** writes the partition
  and the fstab line that activates it at every boot.
* **`swap_kb` is below `need_kb`** - the kernel's image is 2/5 of RAM by default,
  so a 4 GB machine wants about 1.5 GB of free swap and a card smaller than that
  cannot take it. `swap_kb` is the partition's size, not how much of it is in use:
  an idle swap still has all of it free.
* **`resume=no`** - the kernel command line does not say where the image goes, so
  a hibernation could not be restored. That value is baked into the kernel
  partition, so it is added once with `CONFIRM=yes RESUME=yes
  /usr/libexec/hayato/install-kpart.sh` and kept across kernel updates (see
  **The system** page, § Suspend and hibernate).
* **`resume=yes` but `resume_broken=yes`** - the command line says where the
  image goes, but no device on this boot answers to that name: the swap card was
  relabelled, repartitioned or left at home. Hibernating would write the image and
  the next boot would start a fresh session, so the helper refuses. Fix the card
  (`sudo swaplabel -L hayato_swap <device>`) or take the spec out of the boot
  (`CONFIRM=yes RESUME=no /usr/libexec/hayato/install-kpart.sh`).
* **A card says *Hibernating to /dev/...* and then *systemd refused to hibernate:
  ...*** - the helper's own conditions passed, and `systemctl hibernate` said no
  afterwards. It prints its reason in that card instead of the journal, because a
  key that does nothing is invisible: *Not enough swap space* means the swap the
  kernel will resume from is smaller than the image (`need_kb`), and *Access
  denied* means polkit does not trust this session for sleep, the same case
  `sway-suspend` works around.
* **It hibernates and the next boot starts a fresh session** - the image was
  written and the reboot could not find it: `resume=` names a card that is
  missing or was relabelled. `check-system.sh` resolves `resume=` and fails naming
  the spec it cannot find; `sudo swaplabel -L hayato_swap <device>` fixes a
  relabelled card, and `CONFIRM=yes RESUME=no /usr/libexec/hayato/install-kpart.sh`
  takes a card that is gone out of the boot.

## The Developer menu does not offer the stick

**Export my profile** (Alt+Ctrl+D) lists three kinds of target: a mounted
filesystem this session can write to, a partition it can mount with `udisksctl`,
and `~/Downloads` as the fallback. A stick can be missing from the first group
for four reasons, and the list tells them apart by what it does show:

* **It is mounted read-only.** udisks mounts a dirty exFAT or vfat stick `ro`
  and the menu skips it, because the export would fail after the passphrase.
  Unmount it, run `sudo fsck.exfat /dev/sdX1` (or `fsck.vfat`) and plug it back
  in - or format it from **Places → Format a disk**, which is the next row.
* **It is not mounted yet**, so it appears as **Mount LABEL**. Picking it mounts
  it through udisks and writes there; if the mount itself fails, the notification
  carries udisks' own words (`not authorized`, `already mounted`, a filesystem
  error).
* **It is the disk this system runs from.** The same rule as Format a disk
  (`system::disk` in `hayato`) keeps the eMMC and the card this machine
  boots from out of the list, even when a spare partition has nothing mounted.
  That is the guard, not a fault: use a second stick.
* **It is an ext4 stick owned by root.** udisks mounts it, but the session
  cannot write into its root directory; the row disappears from the writable
  list, and `ls -ld /run/media/$USER/LABEL` shows why. Formatting it from Places
  gives it a filesystem the session can use.

`lsblk -f` shows what the kernel has, `findmnt` what is mounted where, and
`udisksctl mount -b /dev/sdX1` does the mount by hand. The archive itself is
ordinary gpg and tar; nothing about the export needs the menu.

## The restored profile did not take effect

The restore writes files into your home and says **log out and back in**, which
is not a suggestion: `~/.bashrc` is read by a new shell, `~/.config/sway` by the
compositor (or `Alt+Ctrl+R` for Studio / `swaymsg reload` — note `Alt+Shift+C` reloads Sway config), and the agents read their account
directories at startup. A terminal opened before the restore keeps the old
environment until it is closed.

* **ssh refuses the restored key** (`UNPROTECTED PRIVATE KEY FILE`): the modes
  travel inside the archive, so this means the extraction did not preserve them -
  `chmod 700 ~/.ssh && chmod 600 ~/.ssh/id_*` is the two-line repair.
* **gpg says a key is unusable after a restore**: an agent started with the old
  `~/.gnupg` may still be holding it. `gpgconf --kill gpg-agent` and try again.
* **The archive is not in the list.** The restore lists every
  `*-profile-*.tar.zst*` on a mounted filesystem, so an archive exported under
  the product's older name is found too. A stick that is plugged in but not
  mounted - a fresh boot leaves it that way - appears as **Mount …**: pick it,
  and the restore mounts it and looks again. If no disk is offered, the four
  reasons in **Export my profile** above say which one it is.
* **The wrong archive was restored.** The restore wrote the profile that was
  there before to
  `~/.cache/hayato/backups/profile-before-restore-<date>.tar.zst`; extract it
  the same way (`tar --zstd -x -C ~`), or pass it to `hayato-profile import` from
  a terminal.
* **The archive will not open**: the passphrase is the only way in (there is no
  recovery key), and gpg's own error is on the card - `Bad passphrase` is a typo,
  `decryption failed` is a damaged archive. Check its size against the `.txt`
  manifest beside it, and re-export from the machine that made it.

## Nothing responds, the machine is thrashing

4 GB and a compressed swap: a runaway process can make everything crawl before
the kernel kills it. `systemd-oomd` is the guard (it kills a hog at 50 % memory
pressure). To see who is responsible:

```sh
ps -eo pid,rss,comm --sort=-rss | head
cat /proc/pressure/memory
```

`Alt+Shift+E` (exit the session) or a VT (Ctrl+Alt+top row with keyd) is the way
out when the session itself is stuck.

## A game does not start

The **Games** row lists what it found; the badge on a row says which part is
missing. `08-games.md` has the full list of platforms and firmware.

- **core** on a retro row: the platform's libretro core is not installed. The
  image installs them from `desktop/packages/games.list`; on a checkout,
  `sudo apt install libretro-snes9x` (or the core named in the row).
- **RetroArch is not installed** at the top of the library: the slim package is
  missing. Build it with `scripts/build-retroarch.sh` and install it with
  `core/scripts/install-retroarch.sh`.
- A PS1 game that asks for firmware needs `scph5501.bin` (US) in
  `~/Games/bios/`; a PC Engine CD needs `syscard3.pce`; an N64 game needs
  nothing.
- A ROM that does not appear is ignored by extension or by the size floor (a
  `README.md` is not a Genesis ROM). Put it under `~/Games`, then press **S**.
- N64 is experimental: the core is built for the Mali-G57 and 640×480, and some
  games do not reach full speed. The F1 menu has the resolution option.
- If the library itself is blank or the GPU misbehaves, start it with
  `HAYATO_GAMES_NO_ACCEL=1`; 2D canvas games still work.

## The gamepad does nothing

A USB or Bluetooth pad is read twice in different places, so first decide
where it fails.

- **In the Games library or any framework menu (root menu, Settings, Files,
  …)**: those are `hayato-*` windows, and `hayato gamepad` types the keys into
  them. Check that it is running (`pgrep -f 'hayato gamepad'`), that `wtype` is
  installed (`command -v wtype`), and that the focused window really is a
  `hayato-*` one. The library's tabs are **← / →**, its list **↑ / ↓**, and its
  options/manual are **X** and **Y** (sent as Alt+O and Alt+M). A plain
  `foot` shell, Firefox and other applications are deliberately not mapped,
  because they may handle a pad themselves.
- **A DualShock 4 does not appear**: hold **PS + Share** until the light bar
  flashes (a steady bar means it is already connected to something, often a
  console — hold the pair buttons again), then choose **Wireless Controller**
  in Settings → Network → Bluetooth. The mapper picks it up as soon as the
  device node appears (it watches `/dev/input`, so it costs nothing while no
  pad is connected).
  `bluetoothctl info <MAC>` shows the link once paired.
- **A pad connects, lights up, then switches itself off**: that is the charge,
  not the pairing. The kernel publishes `ps-controller-battery-<address>`, the
  Controller screen shows it, and below about 15 % a DualShock 4 hangs up
  within seconds of connecting. Charge it, or plug it in by USB, where it also
  works while it charges.
- **A DualShock 3 does not appear**: it has no pairing mode, so it pairs once
  over USB. Plug it in, press **PS** (BlueZ's sixaxis support writes this
  machine's address into it), unplug it and press **PS** again; it then
  connects by Bluetooth.
- **The pad works but the buttons do the wrong thing**: open **Settings →
  Input → Controller** (or **`o` → Controller** in the game library). Every
  button's action is there, and the table can be edited with no pad connected.
  That table is for the framework windows only; inside a game the pad is
  RetroArch's, which reads it through udev from
  `~/.config/retroarch/autoconfig/udev/`. `retroarch --verbose` says
  `Autoconfig: … configured in port 1` when a profile matches and
  `not configured` when the pad is on the fallback mapping. In RetroArch's own
  menu **Circle** confirms (its **A**); **Settings → Input → Swap OK/Cancel
  Buttons** flips that. A change for one game is a remap: **F1 → Quick Menu →
  Controls → Save Game Remap**.
- **The pad rumbles in nothing**: over Bluetooth a DualShock 4 reports zero
  force-feedback effects here; plug it in by USB and it rumbles.
- **A zipped game does not appear, or plays the wrong game**: a `.zip` belongs
  to the platform folder it sits in (`~/Games/nes/Mario.zip`), because its
  extension names no platform, and a zip outside those folders is not a game.
  RetroArch plays the **first ROM inside** the archive, so one game per zip:
  a zip holding several ROMs shows one row and starts whichever file is first.
  PlayStation disc games are not zipped — a `.cue` inside an archive cannot find
  its `.bin` files — and firmware in `bios/` is never zipped either.
- **A game does not start and the library window just closes**: the host that
  runs a game is started by name, so the first `hayato-games` in `PATH` is the
  one that runs. An older copy in `/usr/local/bin` shadows the installed one,
  and it answers "no game with id" for anything its own scan does not know —
  a build from before zipped ROMs, for instance, does not know `nes/*.zip`.
  Its words are kept in `~/.local/state/hayato/games/host.log`, overwritten on
  every launch; `command -v hayato-games` should print
  `/usr/bin/hayato-games`.
- **In the HTML game window only**: the game uses the browser Gamepad API,
  which is separate from the mapper; check that the game calls
  `navigator.getGamepads()` and that the pad is a standard-mapping one.
- **Start the mapper by hand** with `hayato gamepad` (it is single-instance
  through `$XDG_RUNTIME_DIR/hayato-gamepad.pid`), or restart the session so
  `config.d/40-gamepad.conf` runs it.
- **In a retro game**: RetroArch reads the pad through udev and its own
  autoconfig, not through the mapper; check the F1 menu's input settings. An
  HTML game uses the browser's Gamepad API, which is separate again.
- **The pad is connected but the arrows are not**: `evtest /dev/input/eventX`
  shows the kernel events; if `BTN_DPAD_*`/`ABS_HAT0*` never appear, the pad's
  mode switch (XInput vs DirectInput, or a Bluetooth profile) is the problem,
  not Hayato.

## Renamed tools (old name → canonical name)

Every non-hub tool uses one plain name across the menu (`Alt+Space`), window
headers, `.desktop` launchers, and this manual (`hayato-cli/src/tools.rs`).
All old CLI commands, symlinks, and brand names continue to work as search
keywords and aliases.

| Old name / brand | Canonical name | CLI (aliases kept) |
|---|---|---|
| Files (window) | **Filer** | `hayato-filer` |
| Cassette | **Music** | `hayato-cassette` |
| Audio output / Audio & Per-App Mixer | **Sound** | `hayato menu audio`, `bar-audio` |
| Theme Selector / Theme & Appearance | **Themes** | `hayato menu theme`, `hayato-theme-picker` |
| Developer | **Backup & Health** | `hayato menu dev`, `hayato-dev` |
| End a process / Processes | **Activity** | `hayato menu kill`, `hayato-kill` |
| Time zone / Date & Time Studio | **Date & time** | `hayato menu tz`, `hayato-tz` |
| Display arrangement / Display Studio | **Displays** | `hayato menu display`, `hayato-display` |
| Remote Desktop (VNC) / Screen Share (VNC) | **Screen sharing** | `hayato menu vnc`, `hayato-vnc` |
| SSH / Remote Login (SSH) | **Remote login** | `hayato menu ssh`, `hayato-ssh` |
| Auxiliary swap / Memory & Swap Studio | **Swap** | `hayato menu swap`, `hayato-swap` |
| Format a disk / Format Studio | **Format** | `hayato menu format`, `hayato-format` |
| Window switcher | **Windows** | `hayato menu window`, `hayato-window` |
| Run command | **Run** | `hayato menu run`, `hayato-run` |
| Setup Assistant / Personal Setup Assistant | **Setup** | `hayato menu setup` |
| System Installer | **Install Hayato** | `hayato installer`, `hayato-installer` |
| Greeter settings / Greeter Settings | **Login screen** | `hayato menu greeter` |
| Translate Studio | **Translate** | `hayato menu translate`, `translate` |
| Power menu | **Power** | `hayato menu power`, `hayato-power` |
| Lock screen | **Lock** | `sway-lock` |
| About Hayato | **About** | `hayato menu about`, `hayato-about` |
| Hayato Menu | **Menu** | `hayato menu`, `bar-menu` |
