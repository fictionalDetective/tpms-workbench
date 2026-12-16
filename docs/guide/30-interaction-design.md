## 30. Interaction design

**Undo and redo:** every state change is a command object on a history stack, with transactions for drags (one undo step per drag, not per frame) and for multi-field edits. History persists with the project and is visible in a History list. Undo never cancels running jobs silently; it marks their results stale and offers a refit.

#### **Keyboard shortcuts (defaults, all rebindable):**

|Action|Shortcut|
|---|---|
|Command palette|`Ctrl+K`|
|Undo, redo|`Ctrl+Z`,<br>`Ctrl+Shift+Z`(also<br>`Ctrl+Y`)|
|New, open, save, save as|`Ctrl+N`,<br>`Ctrl+O`,<br>`Ctrl+S`,<br>`Ctrl+Shift+S`|
|Export|`Ctrl+E`|
|Run or refine fit|`Ctrl+R`|
|Cancel job, close dialog|`Esc`|
|Frame all, frame selection|`F`,<br>`Shift+F`|
|View tier 1 to 4|`1`,<br>`2`,<br>`3`,<br>`4`|
|Toggle section plane, heatmap|`X`,<br>`H`|
|Switch workspace|`Ctrl+1`to<br>`Ctrl+5`|
|Settings, help|`Ctrl+,`,<br>`F1`|


**Command palette:** fuzzy search across every command, preset, setting, and plugin action, showing shortcuts, available at all times. It is the safety net that keeps the menus small.

**Other conventions:** numeric fields support scrubbing, arrow-key stepping (with `Shift` for coarse and `Alt` for fine), and unit suffixes ( `5mm` , `0.2in` ); right-click context menus on viewport objects and panel headers; drag and drop of `.tpms` and STEP files onto the window; every destructive action has an undo rather than a confirmation, except overwriting files.
