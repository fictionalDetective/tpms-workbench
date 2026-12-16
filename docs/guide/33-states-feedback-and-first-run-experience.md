## 33. States, feedback, and first-run experience

- **Empty states** teach: an empty project shows the preset gallery and a one-line explanation of each workflow, not a blank viewport.

- **Loading and progress:** determinate progress when the total is known (patches done of total), a spinner with elapsed time otherwise, never a frozen window.

- **Errors** appear next to their cause (formula errors under the editor, fit warnings in the Inspector) and are also written to the Log. A toast is for events the user did not just trigger. Error text says what happened, why, and what to try.

- **Autosave and recovery:** autosave to a recovery file every 30 to 60 seconds; after a crash, offer to restore on next launch and attach the minidump location to the crash dialog.

- **First run:** pick a theme and a navigation style, then a three-step guided tour (change a preset, drag a slider, run a fit and export), plus a sample-project gallery with a documented example for each preset.

- **Help:** tooltips with the reason, not just the name, for every technical term (“Thickness: half-width of the wall in field units, not millimetres”); a link from each panel to its manual page.
