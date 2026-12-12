"""The last stage of every generated sound and piece of music: its family's loudness, a peak
ceiling with headroom, and a softening of the band the ear is most sensitive to.

Every generator writes its files through `master(name, x)` (`generate_sounds.write_ogg`, the
bestiary's and the guardians' variations, `generate_music.master`), and `audio_lint.py` checks
the files against the same families. `name` is the file's path under `assets/sounds/` without its
extension (`mob/gnawer/cry1`), or `music/<piece>` for the music.

What it does, in order:

- a gentle low-pass for the families that hiss when synthesised (creatures, armour, spells);
- a presence dip (a peaking cut centred on 3.2 kHz, about 2 to 5 kHz wide) when more than
  `PRESENCE_SOFT` of the sound's energy is in 2-5 kHz: 3 dB at first, deeper only as far as it
  takes to bring that share under `PRESENCE_GOAL` (never past `PRESENCE_MAX_DEPTH`);
- a sound still above `PRESENCE_LIMIT` after it (a chitter, a chime, a reel's clicks: tones that
  are themselves in that band, which no filter moves out of it) is set lower instead, by
  `harshness_drop` of its excess, under its family's target whatever its design;
- the loudness of its family: the loudest 100 ms (K-weighted, as `generate_sounds.loudness`)
  for a short sound, the gated integrated loudness of ITU-R BS.1770 for a loop or the music. The
  level each generator asked for is kept as an intent, halved: a sound designed 6 dB above the
  family's usual level ends 3 dB above its target (at most `SPAN` dB away);
- never above the family's true-peak ceiling (4x oversampled), less a margin for the encoder.

Seamless loops are filtered circularly, so that their seam stays seamless.

Requirements: numpy, scipy.
"""

from dataclasses import dataclass

import numpy as np
from scipy.signal import butter, lfilter, resample_poly, sosfilt

SR = 44100

# The share of the energy in 2-5 kHz, in dB below the whole, above which a sound is softened...
PRESENCE_SOFT = -10.0
# ...and the share it is softened to, a little under the lint's limit (`audio_lint.py`) for the
# encoder's sake
PRESENCE_GOAL = -9.0
PRESENCE_MAX_DEPTH = 6.0
# The share above which a sound must be set lower than its family (checked by `audio_lint.py`)
PRESENCE_LIMIT = -8.0
# The true peak is aimed this far below the ceiling: Vorbis moves the peaks by a few tenths of a dB
ENCODER_MARGIN = 0.7


@dataclass(frozen=True)
class Family:
    name: str
    # "momentary": the loudest 100 ms; "integrated": the gated loudness of the whole
    measure: str
    # The loudness of a sound of the family designed at its usual level `usual`, in LUFS
    target: float
    usual: float
    ceiling: float  # dBTP
    lowpass: float | None = None  # Hz
    presence: bool = True
    keep: float = 0.5  # the part of the designed difference to `usual` that is kept
    span: float = 4.0  # the furthest a sound may end from `target`, in dB


# `usual`: the median level of the family as the generators designed it, measured on the files
# of 2026-12-08 (`audio_lint.py --tsv`)
EFFECTS = Family("effects", "momentary", -24.0, -21.0, -6.0)
CRYSTAL = Family("effects (soft top)", "momentary", -24.0, -18.0, -6.0, lowpass=11000)
CREATURES = Family("creatures", "momentary", -26.0, -20.0, -6.0, lowpass=11000)
INTERFACE = Family("interface", "momentary", -30.0, -22.0, -6.0)
THUNDER = Family("thunder", "momentary", -24.0, -17.0, -6.0)
AMBIENCE = Family("ambience", "integrated", -30.0, -27.0, -6.0)
MUSIC = Family("music", "integrated", -23.0, -23.0, -3.0, presence=False, keep=0.0)

# The first prefix that matches wins
FAMILIES = [
    ("music/", MUSIC),
    ("ui/", INTERFACE),
    ("weather/thunder", THUNDER),
    ("weather/", AMBIENCE),
    ("ambient/", AMBIENCE),
    ("waterfall", AMBIENCE),
    ("portal/hum", AMBIENCE),
    ("gravity/hum", AMBIENCE),
    ("power/hum", AMBIENCE),
    ("power/swish", AMBIENCE),
    ("power/regenerator", AMBIENCE),
    ("mob/", CREATURES),
    ("armour/", CRYSTAL),
    ("spells/", CRYSTAL),
    ("", EFFECTS),
]

# The seamless loops: filtered circularly
LOOPS = {
    "weather/rain",
    "weather/rain_indoor",
    "ambient/wind",
    "ambient/birds",
    "ambient/crickets",
    "waterfall",
    "portal/hum",
    "gravity/hum",
    "power/hum",
    "power/swish",
    "power/regenerator",
    "player/zipline_whirr",
    "player/veil_hover",
    "player/wind_river",
    "player/rocket_roar",
    "vehicle/engine",
    "vehicle/propeller",
    "vehicle/motor",
    "vehicle/ion_thruster",
    "disaster/tornado_roar",
    "disaster/tornado_debris",
    "disaster/eruption_rumble",
    "disaster/lava_hiss",
    "disaster/tsunami_roar",
    "disaster/rushing_water",
}


def family_of(name):
    return next(family for prefix, family in FAMILIES if name.startswith(prefix))


# --- measures ----------------------------------------------------------------


def _channels(x):
    """`x` as (channels, samples)."""
    x = np.asarray(x, dtype=np.float64)
    return x[None, :] if x.ndim == 1 else x


def k_weighted(x, sr=SR):
    """The two filters of ITU-R BS.1770: a head-related high shelf, then a high-pass."""
    gain, q, fc = 3.99984385397, 0.7071752369554193, 1681.9744509555319
    a = 10 ** (gain / 40)
    w = 2 * np.pi * fc / sr
    alpha, c = np.sin(w) / (2 * q), np.cos(w)
    b = [a * ((a + 1) + (a - 1) * c + 2 * np.sqrt(a) * alpha), -2 * a * ((a - 1) + (a + 1) * c), a * ((a + 1) + (a - 1) * c - 2 * np.sqrt(a) * alpha)]
    den = [(a + 1) - (a - 1) * c + 2 * np.sqrt(a) * alpha, 2 * ((a - 1) - (a + 1) * c), (a + 1) - (a - 1) * c - 2 * np.sqrt(a) * alpha]
    x = lfilter(b, den, x, axis=-1)
    q, fc = 0.5003270373253953, 38.13547087613982
    w = 2 * np.pi * fc / sr
    alpha, c = np.sin(w) / (2 * q), np.cos(w)
    return lfilter([(1 + c) / 2, -(1 + c), (1 + c) / 2], [1 + alpha, -2 * c, 1 - alpha], x, axis=-1)


def momentary_max(x, sr=SR):
    """The loudest 100 ms, in LUFS (as `generate_sounds.loudness`, summed over the channels)."""
    y = k_weighted(_channels(x), sr)
    w = max(1, min(int(0.1 * sr), y.shape[1]))
    energy = sum(np.convolve(ch**2, np.ones(w) / w, "valid") for ch in y)
    return -0.691 + 10 * np.log10(energy.max() + 1e-12)


def integrated(x, sr=SR):
    """The gated integrated loudness of ITU-R BS.1770-4, in LUFS (400 ms blocks, 75 % overlap)."""
    y = k_weighted(_channels(x), sr)
    block, hop = int(0.4 * sr), int(0.1 * sr)
    if y.shape[1] < block:
        return momentary_max(x, sr)
    power = np.cumsum(np.concatenate([np.zeros((y.shape[0], 1)), y**2], axis=1), axis=1)
    starts = np.arange(0, y.shape[1] - block + 1, hop)
    z = ((power[:, starts + block] - power[:, starts]) / block).sum(axis=0)
    loud = -0.691 + 10 * np.log10(z + 1e-12)
    z = z[loud > -70]
    if len(z) == 0:
        return -70.0
    relative = -0.691 + 10 * np.log10(z.mean()) - 10
    z = z[-0.691 + 10 * np.log10(z) > relative]
    return -0.691 + 10 * np.log10(z.mean())


def true_peak(x, sr=SR):
    """The true peak, in dBTP: the highest sample once oversampled 4 times."""
    up = resample_poly(_channels(x), 4, 1, axis=-1)
    return 20 * np.log10(np.max(np.abs(up)) + 1e-12)


def _rms(x):
    return np.sqrt(np.mean(x**2)) + 1e-12


def _pass(x, kind, fc, sr):
    """Twice a 2-pole high- or low-pass of the Audio EQ Cookbook (Q 0.707): the slopes of ffmpeg's
    `highpass=p=2,highpass=p=2` the diagnosis measured with, -6 dB at `fc`."""
    w = 2 * np.pi * fc / sr
    alpha, c = np.sin(w) / (2 * 0.7071), np.cos(w)
    if kind == "high":
        b = [(1 + c) / 2, -(1 + c), (1 + c) / 2]
    else:
        b = [(1 - c) / 2, 1 - c, (1 - c) / 2]
    den = [1 + alpha, -2 * c, 1 - alpha]
    return lfilter(b, den, lfilter(b, den, x, axis=-1), axis=-1)


def band_share(x, low=2000.0, high=5000.0, sr=SR):
    """How much of the energy is between `low` and `high` Hz: the RMS of that band less that of
    the whole, in dB (with the filters of the diagnosis, `rapports/.../spec.sh`)."""
    x = _channels(x)
    return 20 * np.log10(_rms(_pass(_pass(x, "high", low, sr), "low", high, sr)) / _rms(x))


def high_share(x, low=6000.0, sr=SR):
    x = _channels(x)
    return 20 * np.log10(_rms(_pass(x, "high", low, sr)) / _rms(x))


def level(x, family, sr=SR):
    return integrated(x, sr) if family.measure == "integrated" else momentary_max(x, sr)


# --- shaping -----------------------------------------------------------------


def _filter(apply, x, loop):
    """`apply(x)`, circularly for a seamless loop: its end leads into its start."""
    if not loop:
        return apply(x)
    n = x.shape[-1]
    return apply(np.concatenate([x, x, x], axis=-1))[..., n : 2 * n]


def _peaking(x, fc, q, gain_db, sr=SR):
    """The peaking filter of the Audio EQ Cookbook (R. Bristow-Johnson)."""
    a = 10 ** (gain_db / 40)
    w = 2 * np.pi * fc / sr
    alpha, c = np.sin(w) / (2 * q), np.cos(w)
    b = [1 + alpha * a, -2 * c, 1 - alpha * a]
    den = [1 + alpha / a, -2 * c, 1 - alpha / a]
    return lfilter(b, den, x, axis=-1)


def presence_dip(x, depth, sr=SR):
    """A cut of `depth` dB centred on 3.2 kHz, about two octaves wide at its half: the band where
    the ear is the most sensitive, and where a synthesised chitter or chime cuts like a whistle."""
    return _peaking(x, 3200.0, 0.7, -depth, sr)


def soften(name, x, sr=SR):
    """The low-pass and the presence dip of `name`'s family. Returns the softened sound and the
    depth of the dip (0 when none)."""
    family = family_of(name)
    loop = name in LOOPS
    if family.lowpass:
        sos = butter(2, family.lowpass, "lowpass", fs=sr, output="sos")
        x = _filter(lambda y: sosfilt(sos, y, axis=-1), x, loop)
    depth = 0.0
    if family.presence and band_share(x, sr=sr) > PRESENCE_SOFT:
        for depth in np.arange(3.0, PRESENCE_MAX_DEPTH + 0.1, 1.0):
            y = _filter(lambda z, d=depth: presence_dip(z, d, sr), x, loop)
            if band_share(y, sr=sr) <= PRESENCE_GOAL:
                break
        x = y
    return x, float(depth)


def harshness_drop(share, limit=PRESENCE_LIMIT):
    """How far under its family's target a sound with `share` dB of its energy in 2-5 kHz is
    set: 0.75 dB a dB above `limit`, at most 5 dB."""
    return float(np.clip(0.75 * (share - limit), 0.0, 5.0))


def master(name, x, sr=SR):
    """`x` (mono, or channels by samples) softened and set to the loudness of `name`'s family,
    under its ceiling."""
    family = family_of(name)
    x = np.asarray(x, dtype=np.float64)
    designed = level(x, family, sr)
    x, _ = soften(name, x, sr)
    wanted = family.target + np.clip(family.keep * (designed - family.usual), -family.span, family.span)
    if family.presence:
        # Half a dB more than the lint asks, for the encoder
        drop = harshness_drop(band_share(x, sr=sr), PRESENCE_LIMIT - 0.5)
        if drop > 0:
            wanted = min(wanted, family.target - drop)
    gain = wanted - level(x, family, sr)
    gain = min(gain, family.ceiling - ENCODER_MARGIN - true_peak(x, sr))
    return x * 10 ** (gain / 20)
