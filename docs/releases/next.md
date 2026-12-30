The next release of eight-rs makes **RANDOM** play finished sounds of the kind you ask for, and puts every FS1R parameter within reach.

- **RANDOM** makes a whole new sound with a small neural network inside the plugin. It works offline. **TYPE** says what you want: a bass, a pad, a kick, something weird or one of 12 others. **AMOUNT** sets how far it moves from the current patch, and **SCOPE** keeps it to the operators, the filter or the effects. **UNDO** takes it back. Volume, pan and controllers stay as they are. A whole new sound (**AMOUNT** at 100%, **SCOPE** on ALL) turns the other parts and the formant sequence off, so the old sound doesn't play on under it.
- **ALL PARAMS** is a new page with every parameter of the FS1R, and a search field.
- **FX** shows all settings of the chosen effects, by name and in their units.
- The Init patches sound different: their effects had been at the lowest settings, and now have the ones that the FS1R gives them. Patches you saved stay as they were.
- After **IMPORT .SYX** of a bank, the status line says that all its patches are listed, and an import on **SETUP** goes to the list.
- Edits reach the sound engine whatever the FS1R's device number is.
- Choosing a file no longer crashes the DAW on Macs where macOS has no file dialog to give, seen on Intel Macs with macOS 26. The dialog can take a minute to open there the first time.
- An EPROM image or a `.syx` file can be dropped on the plugin window.

Before you install:

- If something sounds or behaves wrong, please [open an issue](https://github.com/zerosize-audio/eight-rs/issues).
- It has been played on macOS on Apple silicon. The Windows, Linux and Intel Mac builds pass the automatic tests and load, but nobody has played them much yet.
- The plugins aren't signed by Apple or Microsoft. On macOS, run the commands in `INSTALL.txt` first.
- The plugins contain lookup tables from Yamaha's EPROM, which the GPL doesn't cover. `NOTICE.md` in the zip has the details.
