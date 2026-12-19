## 25. Design goals and principles

The interface has one job: let someone go from an idea to a validated, exportable TPMS lattice quickly, while always showing how trustworthy the result is.

1. **Instant feedback.** Every control that changes the surface updates the viewport within one or two frames, using the cheapest preview tier while the user is dragging, and refining when they let go.

2. **Show the tier.** A visible badge says what the user is looking at: _Live_ (raymarched), _Mesh_ , _Fitted_ , or _B-rep_ . Nobody should mistake a preview for the exportable geometry.

3. **Honest numbers.** Fit error, wall thickness (minimum, mean, maximum, target and achieved relative density, and whether thickness is true uniform or nominal field offset) are always one glance away, with units.

4. **Never block.** All computation runs off the UI thread. A busy app still orbits, pans, and cancels.

5. **Always show where work runs.** A status chip names the device in use (GPU name, CPU, or remote provider), as specified in Section 23.

6. **Safe by default.** Undo and redo for every edit, autosave with crash recovery, and confirmation only for irreversible actions.

7. **Dense for experts, discoverable for beginners.** Sensible defaults, a command palette, tooltips that teach, and a sample gallery, without hiding power features.

8. **One way to do each thing** in the main UI; alternatives (scripts, plugins, command line) are for automation, not for duplicating buttons.
