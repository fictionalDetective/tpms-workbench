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
|U-19|Three usability test rounds covering all three modes, export and project reopen|6|U-12|2|
|U-20|Screenshot tests for light and dark themes at two<br>scales|3|U-02|2|
|U-21|Model mode selector and Specimen panel: domain, cells, family, fit tolerance|4|U-09|2|
|U-22|Gradient distribution editor: parameter table, plots, live map|5|U-21|2|
|U-23|Heterogeneous region editor: region grid, per-region family and parameters, interface preview|6|U-21|2|
|U-24|Target density and calibration controls with target/achieved readout|3|U-21|2|
|U-25|Thickness tolerance, true/nominal badge and curvature warnings|3|U-21, P2-00|2|
|U-26|STL and CSV export options, tier warning and result summary|3|U-12|2|
|U-27|Project save, load, autosave and crash-recovery UI|4|P2-06, U-03|2|


These total about 116 developer-days: the original 88 plus 28 for the product-scope UI tasks. The Phase 2 provisional estimate in Section 3 is 140 to 160 days, to be re-baselined after P2-00; that figure covers the engine, backends, lattice assembly, exports and projects as well. If time is short, cut optional items in this order: node graph (U-08), localisation (U-16), shortcut rebinding (the rebinding half of U-13), then the third usability round. **Do not cut U-21 to U-27**: they carry the purpose-level acceptance gates for the three modes, target density/thickness, exports and project archive. Recheck the total when you write the Phase 2 task table.
