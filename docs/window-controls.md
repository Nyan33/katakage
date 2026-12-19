# Native window controls

The standard browser window places three small triangular buttons at the right of its own title strip: Minimize, Maximize/Restore, then Close on the outside. Their fills are neutral at rest. Hovering the group reveals raspberry Close, amber Minimize, and blue Maximize (or Restore) with their symbols. Keyboard focus is visible without moving the mouse. The content viewport and its game board keep their original height.

Press and drag the empty title strip to move the actual window. The narrow edges and corners request a system resize when the window is not maximized. Close uses the ordinary browser close path, including its normal session save. A separately opened local app keeps its system decorations; it never receives a second set of controls.

These buttons ask the Winit window manager to perform the operation. They do not imitate it by resizing a rectangle in the UI. A backend that rejects a client-side move or resize is allowed to give the window back to native decorations. Windows Snap layouts and their hover affordance are not promised.

Native tests for the ordinary window are for a disposable desktop or CI. The Windows test operates on one child PID and window handle only; the Linux gesture test creates its own authenticated, TCP-disabled Xvfb with a real Openbox window manager. Openbox is a CI fixture dependency, not a Katakage runtime dependency.
