## 37. UI task breakdown

|ID|Task|Days|Depends<br>on|Phase|
|---|---|---|---|---|
|U-01|Design tokens and theme module (light, dark,<br>contrast test)|2|P0-13|2|
|U-02|UI kit widgets: scrub field, unit slider, section<br>header, status chip, tier badge, legend|5|U-01|2|
|U-03|Command objects, history stack, undo and redo<br>transactions|4|P0-11|2|


|ID|Task|Days|Depends<br>on|Phase|
|---|---|---|---|---|
|U-<br>04|Dock workspaces, presets, persistence, reset|3|P0-12|2|
|U-05|Viewport shell: navigation presets, view cube,<br>picking, section plane|6|P1-26|2|
|U-06|Formula editor with error spans, highlighting,<br>autocomplete, preset gallery|6|P1-03|2|
|U-07|Parameter panel with expression fields and<br>scrubbing|3|U-02|2|
|U-08|Node graph editor (<br>`egui-snarl`) with live slice<br>previews|8|U-06|2|
|U-09|Lattice and domain inspector|3|U-02|2|
|U-10|Fit and Quality inspector with heatmap legend<br>and statistics|4|P1-15|2|
|U-11|Jobs panel, toasts, Windows notifications|4|C-01|2|
|U-12|Export dialog and post-export summary|3|P1-25|2|
|U-13|Command palette and shortcut system with<br>rebinding|4|U-03|2|
|U-14|First-run flow, sample gallery, tooltips|4|U-06|2|
|U-15|Accessibility pass: AccessKit, keyboard audit,<br>contrast and colour-blind checks|4|U-02|2|
|U-16|Localisation infrastructure (<br>`fluent`), string<br>extraction|2|U-02|2|
|U-17|Plugin manager and declarative panel renderer|8|Phase 3|3|
|U-18|Hi-fi mock-ups (Section 36)|6|none|before<br>2|
|U-19|Three usability test rounds with analysis and fixes|6|U-12|2|
|U-20|Screenshot tests for light and dark themes at two<br>scales|3|U-02|2|


These total about 88 developer-days. The Phase 2 estimate in Section 3 (90 days) covers the engine, backends, lattice assembly, and projects as well, so **a UI of this ambition probably pushes Phase 2 beyond that figure.** Recheck when you write the Phase 2 task table. If time is short, cut in this order: node graph (U-08), localisation (U-16), shortcut rebinding (the rebinding half of U-13), then the third usability round.
