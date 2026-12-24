# Command line

[Back to the README](../README.md)

Everything the app does also works from a terminal. Running `klavuro` with nothing after it opens the app.

The [one line installer](../README.md#good-to-know) for Mac and Linux sets up the `klavuro` command. If you installed Klavuro another way, use the full path instead:

- **Mac:** `/Applications/Klavuro.app/Contents/MacOS/Klavuro`
- **Linux:** the `Klavuro` file in the folder you unpacked
- **Windows:** `%LOCALAPPDATA%\Programs\Klavuro\Klavuro.exe` (still in `Programs\NoteFall` if you had the app before it was renamed). It works quietly, without printing its progress. `--soundfont`, `--engine`, `--onset-threshold` and `--min-note-ms` are only for Mac and Linux.

```bash
# a MIDI straight to a video next to it (song-klavuro.mp4), with piano sound
klavuro song.mid

# YouTube shape, other colours, a title
klavuro song.mid --format youtube --theme neon --title "Clair de Lune"

# a recording, no MIDI anywhere
klavuro performance.mp4

# MIDI for the notes, your real recording for the sound
klavuro song.mid --audio recording.wav

# blocks as long as the pedal holds them
klavuro song.mid --sustain pedal
```

## Options

| option | what it does |
| --- | --- |
| `-o, --out FILE` | where to save it. Default: next to your song, called `name-klavuro.mp4` |
| `--format` | `phone` (1080x1920, default), `youtube` (1920x1080) or `square` (1080x1080) |
| `--size WxH` | any exact size, like `1440x2560` |
| `--fps N` | frames per second. Default 60, and 30 renders twice as fast |
| `--theme` | `default`, `sunset`, `ocean`, `neon`, `gold` (glowing notes on a dark stage), `paper` (sketchbook with note and chord names), `watercolour` (soft paint on cream paper), `washi` (journal: washi tape on a dot grid), `riso` (pink and blue ink print) or `moonlit` (gold notes under a night sky) |
| `--title TEXT` | text in the top left |
| `--audio FILE` | sound to put under the video |
| `--silent` | no sound at all |
| `--soundfont FILE.sf2` | a real sampled piano for the sound (needs [FluidSynth](https://www.fluidsynth.org) installed) |
| `--sustain keys/pedal` | block length, see [the sustain pedal](guide.md#the-sustain-pedal) |
| `--split NOTE` | colour by pitch instead of by track, like `--split C4` |
| `--lookahead SECONDS` | how much of the future you see above the keys |
| `--lead-in SECONDS` | wait before the first note lands |
| `--no-sparks`, `--no-bar-lines`, `--no-progress` | turn those bits off |
| `--no-hands` | hide the animated hands |
| `--workers N` | how many CPU cores to draw with |
| `--keep-midi FILE` | save the notes heard in a recording, so you can fix them and render again |
| `--engine` | how recordings are listened to: `piano` (piano-only model, downloaded once), `basic` (Basic Pitch, small, any instrument) or `auto` (piano, falling back to basic) |
| `--onset-threshold`, `--min-note-ms` | recording tuning. A higher threshold means fewer made up notes, lower catches soft notes |

Run `klavuro --help` for the full list.
