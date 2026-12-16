## 27. Main window layout

The default **Design** workspace uses four regions around a central viewport, built with `egui_dock` so every panel can be moved, tabbed, floated, or collapsed.


|`+---------------------------`<br>`------+`<br>`| File  Edit  View  Compute`<br>`[Ctrl+K]|`<br>`+------------------+--------`|`-------------------------------------------------`<br>`Plugins  Help   [Design|Analyze|Export|Jobs]`<br>`-----------------------------------+-------------`|
|---|---|
|`------+`<br>`| FIELD            |  [Live|`<br>`|`|`Mesh|Fitted|B-rep]  [Section] [Heat]|  INSPECTOR`|
|`|  Preset: Gyroid v|`<br>`[Fit]   |`<br>`|  Formula:        |`<br>`|`|`|  [Lattice]`<br>`|  [Metrics]`|
|`|  sin(x)*cos(y)...|`<br>`|`|`3D VIEWPORT                    |`|
|`|  Level c  [0.00] |`<br>`10 mm |`|`(orbit, pan, zoom, cube gizmo)     |  Cell size`|
|`|  Thickness [0.30]|`<br>`50x50x50  |`|`|  Domain`|
|`|  Cell size [10  ]|`<br>`stats  |`|`|  Thickness`|
|`|  Parameters      |`<br>`max   |`<br>`|                  |   tier`<br>`%    |`<br>`+------------------+--------`<br>`------+`<br>`| JOBS | LOG | CONSOLE | PLO`<br>`(collapsible)     |`<br>`| Fit cell 3/12 ######-----`<br>`|`<br>`+---------------------------`|`|  min  mean`<br>`badge: Fitted    error <= 0.008 mm |  Volume 31.4`<br>`-----------------------------------+-------------`<br>`TS`<br>`local GPU            [cancel]`<br>`-------------------------------------------------`|
|`------+`<br>`| [GPU: RTX ...] [Tol 0.001`<br>`1.2G]|`<br>`+---------------------------`<br>`------+`|`L] [mm] [Autosaved 12:03] [Job: fitting 52%] [Mem`<br>`-------------------------------------------------`|


**Region sizes (defaults, all resizable and remembered):** left dock 280 px, right dock 320 px, bottom dock 220 px and collapsed until a job runs or the user opens it, minimum window 1100 by 700 px. The viewport takes all remaining space and is the visual focus; docks use a quieter surface colour.


#### **Panel inventory**

|Panel|Contents|Default dock|Phase|
|---|---|---|---|
|Field|Preset gallery, formula editor, level,<br>thickness, cell size, named<br>parameters|Left|2|
|Node graph|Compose fields (blend, grade,<br>threshold, thickness maps)|Tab beside Field, or<br>floating|2|
|Viewport|3D view, view-tier switcher,<br>section plane, overlays|Centre|1 (basic),<br>2|
|Inspector: Lattice|Domain shape and size, repetition,<br>symmetry|Right|2|
|Inspector: Fit and<br>Quality|Tolerance, degree, error heatmap<br>legend, per-patch statistics,<br>warnings|Right|2|
|Inspector: Metrics|Volume fraction, surface area,<br>thickness distribution, plugin<br>metrics|Right|2 and 3|
|Jobs|Queue, progress, device used,<br>cancel, retry|Bottom|2|
|Log and Console|Structured log with filters; later a<br>script console|Bottom|0 and 5|
|Plots|Error and thickness histograms,<br>sweep results|Bottom|2 and 6|
|Compute|Devices, policies, privacy lock,<br>benchmarks (Section 23)|Settings window|2 and 4|
|Plugin manager|Installed plugins, capability<br>approvals, logs|Settings window|3|
|Diagnostics|Adapter, limits, build info, copy to<br>clipboard|Help menu|0|
