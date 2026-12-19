## 28. Workspaces

A workspace is a saved layout plus a default viewport mode. Users can create their own; the built-ins are:

|Workspace|Purpose|Layout emphasis|
|---|---|---|
|**Design**|Shape the field and lattice|Field panel left, large viewport, Inspector right,<br>bottom dock hidden|
|**Analyze**|Check quality and metrics|Fitted view with error heatmap on, Fit and<br>Metrics tabs open, Plots visible|
|**Export**|Prepare the file|Export dialog docked right, B-rep view,<br>validation checklist|
|**Jobs**|Watch heavy or remote<br>work|Jobs and Log large, viewport small|
|**Plugins**|Develop or run plugins|Plugin panels and console in front|


Switching workspaces never loses state; it only rearranges panels. Switch with `Ctrl+1` to `Ctrl+5` .

**Model type is a project property, not a workspace.** A project is **Uniform**,
**Gradient** or **Heterogeneous** (D-012). The Design workspace shows a Model selector
and a Specimen panel; switching mode preserves compatible parameters and warns about
parameters that cannot be carried over. The node graph is an optional advanced view of
the same field, not the way to choose a mode.
