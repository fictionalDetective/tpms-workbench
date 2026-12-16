## 34. Plugin UI

Plugins describe panels declaratively (a JSON schema or WIT record) and the host renders them with the same widgets as the core app, so plugin panels look native and cannot break the layout or the theme.

|Widget|Notes|
|---|---|
|Label, heading, separator, markdown text|Read-only text with limited formatting|
|Number, slider, checkbox, dropdown, text<br>field|Bound to named plugin parameters, with units<br>and ranges|
|Button|Triggers a named plugin action|
|Table|Columns, rows, optional sort|
|Plot|Line, scatter, bar from provided data (rendered<br>by<br>`egui_plot`)|
|Progress and status|Determinate or indeterminate|
|File picker|Goes through the host dialog, subject to the<br>plugin’s approved filesystem scope|
|Viewport overlay request|Colour a field or draw simple primitives, rate-<br>limited by the host|


A plugin panel that errors or times out shows an inline error state with a restart button; it never freezes the host UI. Every plugin panel carries a small badge showing its name and the capabilities it holds.
