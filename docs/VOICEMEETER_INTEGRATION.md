# Adding Custom Audio Backends (e.g. VoiceMeeter)

`RustyVolumeMeter` isolates all rendering, glass physics, and OSD animations inside `src/core/` behind `crate::platform::AudioBackend`:

```rust
pub trait AudioBackend {
    fn name(&self) -> &'static str;
    fn current(&self) -> AudioSnapshot;
    fn set_volume(&self, volume: f32);
    fn toggle_mute(&self);
}
```

## Notes for Future VoiceMeeter Support (Windows)

Because VoiceMeeter bypasses the default Windows CoreAudio (`IAudioEndpointVolume`) master slider by routing audio through its virtual ASIO/WDM buses, supporting VoiceMeeter cleanly does **not** require changing the renderer or overlay window:

1. **Dynamic Loading**: Load `VoicemeeterRemote64.dll` at runtime via `LoadLibraryW` (installed with VoiceMeeter under `%ProgramFiles(x86)%\VB\Voicemeeter\VoicemeeterRemote64.dll`) so users without VoiceMeeter incur zero dependency or startup cost.
2. **Lifecycle**: Call `VBVMR_Login()` on init and `VBVMR_Logout()` on `Drop`.
3. **Dirty Detection (~60 Hz / event check)**: Poll `VBVMR_IsParametersDirty()` — when non-zero, read the configured target bus (e.g., `Bus[0].Gain` in `-60.0..+12.0` dB and `Bus[0].Mute`).
4. **Scalar Mapping**:
   - UI `0.0..=1.0` maps to `-60.0..=0.0` dB (with a standard perceptual curve or `min(gain_db, 0.0)`) via `VBVMR_SetParameterFloat("Bus[0].Gain", db)` and `VBVMR_SetParameterFloat("Bus[0].Mute", ...)`.
5. **Configuration**: Expose `audio_backend = "auto" | "wasapi" | "voicemeeter"` and `voicemeeter_target = "Bus[0]"` in `config.toml` (`src/config/mod.rs`).

If the VoiceMeeter Remote DLL is unavailable or `VBVMR_Login()` fails, the selector falls back cleanly to standard WASAPI.
