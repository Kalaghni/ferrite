# FERRITE Mouse 4 / Mouse 5 patch

Based on miniquad 0.4.11 from crates.io. Upstream MIT and Apache-2.0
licenses are preserved. Registry metadata, lockfiles and debug output are
excluded from this source copy.

Two behaviour changes: two extra mouse buttons, and X11 raw mouse motion
(below).

Extra mouse buttons:

- Extra1 = Mouse 4 / Back; Extra2 = Mouse 5 / Forward. Existing enum values
  remain unchanged.
- Windows forwards WM_XBUTTONDOWN/UP using the high-word XBUTTON id and
  returns TRUE for handled messages.
- X11 forwards buttons 8/9 and leaves wheel buttons 4..7 untouched.
- Wayland maps BTN_SIDE/BTN_BACK and BTN_EXTRA/BTN_FORWARD.
- macOS reads NSEvent.buttonNumber for otherMouseDown/Up instead of mapping
  every extra button to Middle.
- The web bridge accepts extra buttons; the included gl.js prevents their
  default navigation while interacting with the canvas.

Native backends use shared translation helpers in src/event.rs. Their
unit tests run without a window, device, native desktop or additional
test dependencies:

    rustc --edition 2018 --test vendor/miniquad/src/event.rs -o target/miniquad-mouse-tests.exe
    target/miniquad-mouse-tests.exe

Macroquad's generic mouse state requires no patch. FERRITE's binding UI
handles capture, labels and config serialization separately. Cross-platform
translation tests do not replace a physical-device test on each platform.

## X11 raw mouse motion

With the cursor grabbed, macroquad's mouse position follows XInput2 raw
motion. Upstream took the event's first two raw values as (dx, dy). Raw
values are packed by the valuator mask, so a y-only movement was read as x;
and pointers with absolute valuators (XWayland under WSLg, VNC and RDP
sessions, VMs, tablets) report positions, which upstream added to the mouse
on every event: a grabbed view spun and pinned itself to the floor.

`src/native/linux_x11/raw_motion.rs` reads x and y by the mask, turns
absolute positions into deltas against the device's previous position
(scaled to the screen), and ignores absolute devices once a relative one has
reported, since XWayland reports one movement on both. `xi_input.rs` asks
XIQueryDevice once per source device for its valuator modes. The event
selection is unchanged, so sensitivity on an ordinary relative mouse is
exactly as before. `declare_module!` now separates extra fields with commas
so the XI module can hold that state. The tests need no X server:

    rustc --edition 2018 --test vendor/miniquad/src/native/linux_x11/raw_motion.rs -o target/raw-motion-tests.exe
    target/raw-motion-tests.exe
