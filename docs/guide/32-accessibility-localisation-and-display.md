## 32. Accessibility, localisation, and display

- **Keyboard:** every control reachable and operable by keyboard, a visible focus ring, logical tab order, and no keyboard traps in docks or dialogs.


- **Screen readers:** egui has an AccessKit integration through eframe, but its coverage is limited, especially for custom widgets and the 3D viewport. Enable it, test with Windows Narrator, document known gaps honestly, and give the viewport a text alternative (a summary panel of the model’s key numbers).

- **Scaling:** UI scale from 75 to 200 percent independent of OS DPI, crisp on per-monitorv2 setups, tested at 100, 150, and 200 percent and when moving between monitors.

- **Colour:** never use colour alone to convey meaning (add icons or text to status chips and heatmap legends); verify with a colour-blindness simulator.

- **Localisation:** externalise every user-visible string from the first panel (the `fluent` crate is a good fit), keep numbers and units locale-aware, and ship English first. Do not concatenate sentences from fragments. Right-to-left layouts are out of scope initially.

- **Units:** millimetres by default, with inches and micrometres selectable per project; the unit is always shown next to a value.
