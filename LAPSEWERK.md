# LightCraft for Lapsewerk

Snapshot of [storytold/lightcraft](https://github.com/storytold/lightcraft) at
`db37923ad` (2026-12-21; before that `fdcfc4e5a` of 2026-11-22; first snapshot `5194cc20dea06d725079ac162c6912fc1f0d3a78`) (MIT OR Apache-2.0, licences and NOTICE unchanged; upstream `.github/workflows` left out), with additive
patches used by Lapsewerk. Upstream behaviour is unchanged except where a patch below says so (the a6400's matrices for
the a6100, a6600 and ZV-E10, and the minifying prefilter: the area box `Downscale::Area` as the default).

## Patch: one camera look for a sequence

For raws without colour matrices (Sony, Nikon, Canon …) LightCraft fits a look to each file's embedded JPEG. In a
time-lapse each frame then gets a slightly different look (the camera's JPEG processing, e.g. Sony DRO, changes per
frame), which flickers and hides the camera's exposure steps.

- `files::camera_look_of(bytes)` – the look `load_vec` would fit to this file
- `files::load_vec_with_look(bytes, max_edge, &look)` – develop with a given look
- `files::fs_loader_with_look(Arc<CameraLook>)` – a `FileLoader` for `Session::media.file_loader`
- `CameraLook` is public (re-exported from the crate root)
- Test `files::tests::camera_look_of_matches_load`: a file developed with its own look is pixel-identical to `load_vec`

Candidate for an upstream pull request (only with the owner's approval; that would be public).

## Patch 2 – `RawImage::normalized` without per-sample black-level lookups

The black level of each sample (repeat pattern + column delta) is computed once per pattern row instead of with two
divisions and three lookups per sample; the sums are the same in the same order, so the result is bit-identical
(test `normalized_matches_the_per_sample_black_level` compares against the per-sample version for 1 and 3 samples a
pixel, integer and float data with NaN, patterns 1×1 to 3×2, with and without deltas). Sony A7 IV: raw decode
43 → 34 ms a frame. Plain performance change; offered upstream only with the maintainer's consent.

## Patch 3 – hot pixels repaired before the mosaic is read

`RawImage::repair_samples(indices)` replaces listed mosaic samples with the median of the nearest same-colour samples
that are not listed themselves (5 × 5, 7 × 7 if fewer than four). `files::load_vec_for_sequence` /
`fs_loader_for_sequence(look, defects)` load a sequence frame with an optional shared look and the sequence's hot
pixels repaired right after decoding (not for reduced copies, whose sample positions differ). `fs_loader_with_look`
and every existing caller behave as before (`defects: None`). Tests: `repair_samples_takes_the_same_colour_neighbours`;
engine + raw suites 1925 passed. Lapsewerk finds the samples by comparing frames (`lapsewerk_core::defects`).

## Patch 4 – one look for every frame, fitted or not

A night sky (Sony A6700, ISO 800, 15 s) showed a second way per-frame looks flicker: the JPEG fit is refused for most
frames (too few colour pairs) and accepted for a few, which then render about ¾ stop darker than the rest (3 of 169
frames; the raw data agree within 0.05 stops). `files::SequenceLook` says how a sequence's frames get their look:
`Own` (as `load_vec`), `Shared(Arc<CameraLook>)` (as `load_vec_with_look`) or `Unfitted` (no JPEG fit tried for any
frame: the colour matrices, else the spectral ones, else the neutral fallback, with the default tone).
`load_vec_for_sequence` and `fs_loader_for_sequence` take a `SequenceLook` instead of `Option<CameraLook>`; every other
caller behaves as before. Test `sequence_looks_are_one_look_for_every_frame`: with `Unfitted`, a frame whose fit is
refused renders exactly as `load_vec` and one whose fit is accepted gets no fitted tone; `Shared` gives every frame
the shared tone.

## Patch 5 – a crs sidecar's crop on a turned raw

`crs:Crop*` are on the stored image, before the file's orientation; LightCraft's crop is on the oriented photo. A
catalog's crop was already turned (`lightroom_catalog::catalog_crop`), an XMP sidecar's was not: a portrait
raw (Sony A7 IV, `tiff:Orientation="8"`) showed a region a quarter turn off (a time-lapse of a city at sunrise came out
all sky). `parse_sidecar` now turns a `crs:` crop by the sidecar's own `tiff:Orientation` and stored size
(`tiff:ImageWidth`/`ImageLength`, else `exif:PixelX/YDimension`, else 3:2), with the catalog's function (now
`pub(crate)`). Files without an orientation (or 1) are unchanged. Test
`crs_crop_of_a_turned_raw_lands_on_the_oriented_photo`; engine suite 1314 passed.

## Patch 6 – a crs sidecar's masks on a turned raw

Like the crop (patch 5), a crs sidecar keeps a mask's geometry on the stored image. A portrait raw's radial filter over the
horizon (`crs:Left/Right/Top/Bottom` narrow and tall at the stored image's left) landed as a narrow band at the left
edge: a visible stripe in a time-lapse sky, and the horizon not toned. `crs_masks::orient_masks` turns every point of
a mask (linear start/end, radial centre, brush points) by the sidecar's `tiff:Orientation` and swaps a radial's radii
on a quarter turn (a mirror turns its angle). Called from `parse_sidecar` beside the crop. Test
`crs_radial_of_a_turned_raw_lands_on_the_oriented_photo`; engine suite 1315 passed.

## Update 2026-11-22 – onto upstream `fdcfc4e5a`

The patches above were carried onto upstream `main` (1527 commits newer). Upstream's loaders now take a
`RawDecode` (imported camera profile, single-photosite outlier repair): `load_vec_with_look`,
`load_vec_for_sequence`, `fs_loader_with_look` and `fs_loader_for_sequence` take and pass it on, and the
sequence's hot pixels are repaired before upstream's own outlier pass. `camera_look_of` mirrors upstream's
DNG lens-opcode handling (`with_dng_lens_ops`). Patches 5 and 6 still apply: upstream turns face regions by a
sidecar's orientation, not a `crs:` crop or masks. Tests: raw suite, engine `files::`/sidecar/crs suites, and the
look tests against five Sony A7 IV raws (`LIGHTCRAFT_CORPUS`: 2 checked pixel-identical, 5 shared).

## Patch – the camera look fit pairs the sensor with the camera JPEG through the file's own lens correction only

`files::load` (`camera_lens`): a lens database's profile (lensfun) is a correction the camera never applied to its
JPEG; warping the sensor proxy with it before fitting the look misaligned sensor and JPEG (Viltrox 25 mm on an a6400),
the fit failed and the photo fell back to the darker neutral colour (a city series: sky 82 instead of 112 of 255). The fit
now uses only a correction from the file itself; the rendered picture still gets the profile. Behaviour change
against upstream: photos with a database profile keep their fitted look.

## Patch – same-sensor matrices for Sony APS-C bodies

`spectral::SAME_SENSOR`: ILCE-6100, ILCE-6600 and ZV-E10 use the ILCE-6400's matrices (one 24.2 MP Exmor sensor):
their white balance reads in Kelvin instead of the relative placeholder. The colour look stays the JPEG fit.

## Patch – no dark rings around bright lights when minifying

`geometry::Frame::sample` / `sample_windows` prefilter (area downscale before the bilinear resample) with a tent filter
instead of Mitchell. Mitchell's negative lobes (about −3 %) in linear light, next to a lamp or a planet fifty times
brighter than the sky, pushed the neighbours below zero, which clipped to black: dark rings around city lights and
Jupiter in a night time-lapse (a city series at 540×960: 204 black pixels in 10 frames, a star field at 320×180: a ring of zeros
around Jupiter). The tent never goes negative: none left; detail 4 % softer by the mean gradient.

## Patch – minifying prefilter: the area box

The prefilter (area downscale to the output's scale before the bilinear resample) averages each output pixel's own
area (box) instead of a tent twice as wide. The tent never went negative but blurred: a city series at 540 × 960
kept 136 of its detail (variance of the Laplacian; the earlier workflow's film 255), a lake at 1620 × 1080 237
(the same render made at 4096 and box-scaled: 772). With the box: 265 and 511, still never negative (no dark rings
next to lights: 8 pixels darker than 25 beside a light in 10 night frames, 75 with the tent), flicker unchanged
(0.0012 stops), and a star field shows 427 stars a frame instead of 233.

## Patch – lens correction and crops sampled from twice the scale

`geometry::Frame::sample_plan`: a frame that is not shown whole (a lens correction's warp, a crop or turn) is
prefiltered to twice the output's scale before its bilinear step. That step lands at fractional places and averaged
two prefiltered pixels: with a lens database's correction a city series at 540 × 960 kept 237 of its detail
(variance of the Laplacian) against 397 uncorrected; now 297, without moiré. A frame shown whole keeps the single
prefilter (the render goldens are unchanged).

## Update 2026-12-21 – onto upstream `db37923ad`

The patches above were carried onto upstream `main` of 2026-12-21 (process V28 the latest, `LOOK_VERSION` 38).

- One look for a sequence, `RawImage::normalized`, `repair_samples`, the crs crop and masks on a turned raw:
  unchanged. The look choice now goes through upstream's `fitted` lens (a file's own correction, else a profile
  chosen by hand in `RawDecode::lens`, else the database's); `camera_look_of` takes the file's or the database's
  (no `RawDecode`). `starting_colour_fixed`/`starting_colour_unfitted` sit beside upstream's
  `starting_colour_at_file_gain` and `correspondence_correction`.
- The camera look fit with only the file's own lens correction: dropped. Upstream now tries a lens database's
  warp only as a candidate that is kept when it lines up with the camera JPEG better than the uncorrected sensor
  (geometry-gated, `LOOK_VERSION` 27, `camera_preview::proxy::align_profile_geometry`), and applies only the share
  of the database's vignetting the JPEG shows (`LOOK_VERSION` 26, `camera_vignetting_amount`). A misaligned warp
  therefore falls back to the uncorrected pairing, which is what the patch did. Not checked against a lens
  database here (none installed); a city series (a6400 + Viltrox 25 mm) without one fitted 5 of 5 frames.
- Same-sensor matrices for the a6100, a6600 and ZV-E10: still needed (upstream lists only Fujifilm bodies), kept.
- Minifying prefilter: upstream now chooses the filter per render (`RenderRequest::downscale`, `Frame::downscale`):
  `Downscale::Smooth` (Mitchell) and `Downscale::Sharp` (Lanczos-3, which `Session::export_job` sets, #2970). The
  area box is a new `Downscale::Area`, the default of `RenderRequest` and `Frame`; `Smooth` and `Sharp` keep
  upstream's filters. **A caller that renders through `export_job` gets `Sharp` (negative lobes, dark rings next to
  lights) and sets `job.request.downscale = Downscale::Area` to keep the area box.** The twice-scale prefilter for
  warped, cropped or turned frames sits on upstream's reduction of the larger axis and its sharp threshold.
- Upstream `.github/workflows` left out, as before.

Tests (release profile): `lightcraft-raw` 130 unit + all integration tests passed; `lightcraft-pipeline` 550 unit
+ 7 integration passed (V1/V2 render goldens unchanged from the previous snapshot); `lightcraft-engine` lib tests
`files::`, `sidecar`, `crs`, `camera_preview`, `geometry`, `lightroom_catalog`: 753 passed. Look tests against
corpus raws (`LIGHTCRAFT_CORPUS`): Sony A7 IV (5 frames), a6400 (5) and A6700 night sky (10): 2 checked
pixel-identical each, every frame fitted and shared.

## Patch – a given tonal range for Highlights (process V18)

Process V18 makes Highlights act relative to each frame's own tonal range (`docs/hs-range.md`). In a time-lapse with
moving clouds that range moves from frame to frame, and so does the strength of Highlights: a mountain series with two
keyframes at Highlights −49 and −79 flickered 0.0199 stops as seen instead of 0.0153 under the previous snapshot (with
Highlights at 0: 0.0163 against 0.0159).

- `RenderRequest::hs_range: Option<FrameRange>`: a range given with the request, which `plan` takes instead of
  measuring the frame's own (only where Highlights is in use, as before; `None` measures, the default of
  `RenderRequest::fit`).
- `lightcraft_pipeline::frame_hs_range(src, info, settings, request)`: the range a render of these settings measures,
  on the same 384 px proxy and frame, whatever Highlights is set to (`None` before V18).
- `RenderJob::with_hs_range` sets the request's range and keys the result apart (never kept as the view preview);
  `RenderJob::run_measuring_hs_range` runs the job and measures the range on the source it decoded (no second decode).

Lapsewerk measures every frame's range during its measuring pass, evens it over time and gives it back to each render.
Tests: `tests_window::a_given_highlights_range_replaces_the_measured_one`; `lightcraft-pipeline` 551 unit tests and the
GPU equivalence test `hs_range_matches` passed (release).

## Patch – saturated colours eased into the output gamut (`RenderRequest::soft_gamut`)

The gamut map to the output (`gamut_map_to`) desaturates a colour outside the gamut until it touches the edge: every
colour beyond lands on the edge, so a smooth turquoise lake or a bright blue sky shows a flat channel at 0 or at white.
A mountain lake at sunrise (Sony ZV-E10, process V28) had red at 0 on about 20 % of each frame (the water), the
reference renders of the same sidecars on 0.3 %.

- `finish::soft_gamut(r, luma, peak)`: before the gamut map, a colour's reach towards the edge (1 on it: the largest of
  each channel's share of the way from its luminance to 0 or to the peak) is kept up to 0.8 and compressed above, so
  that a colour 1.6 times as far out lands on the edge (the usual gamut compression curve,
  `knee + s·x / (1 + x^1.2)^(1/1.2)`). Luminance and hue stay; what lies beyond 1.6 is left to the gamut map.
- `RenderRequest::soft_gamut` (default `false`: upstream's output unchanged), `FinishParams::soft_gamut`, the GPU
  kernel's `soft_gamut` (fields `SOFT_GAMUT`, `SOFT_GAMUT_K`); `RenderJob::with_soft_gamut` sets it and keys the
  result apart. Not with soft proofing.

Measured (the lake, 5 frames at a keyframe): red at 0 on 20.9 % → 1.1 % of the frame, mean ΔE against the gamut map
alone 0.41; a city at dusk and a star field 0.01, the end of a mountain series 0.09, an orange night sky lit by a town
2.4 (its most saturated colours, 0.8–1 of the way to the edge, a little paler). Tests:
`finish::tests::soft_gamut_eases_saturated_colours_into_the_gamut`, `tests::soft_gamut_keeps_a_turquoise_off_the_gamut_floor`,
GPU `equivalence::soft_gamut_matches`.

## Patch – exposure offsets of Sony bodies for the default base curve (process V18)

A DCP profile without a tone curve of its own (a camera's standard profile) renders with the fitted default curve, shifted by the
camera's exposure offset (`default_tone::camera_ev`); Sony bodies had none, so a series developed with such a DCP came
out 6.6–8.8 L* darker than the reference renders of the same sidecars through the same profile (and darker than the
camera look). `CAMERA_EV` now has the ZV-E10 (+0.26, measured on 9 edited keyframe frames of a time-lapse) and the
ILCE-7M4 (+0.40, measured on a whole time-lapse of 489 frames: its 6 keyframe frames rendered alone asked for +0.22,
but the movie then came out about 4 L* darker than the reference renders, also at the keyframes;
`docs/default-tone.md`), and the ZV-E10's offset for the a6100, a6400 and a6600, which share its
sensor. The reference renders are JPEGs in BT.2020 primaries with gamma 2.4; a first measurement read them as sRGB and
set +0.64 and +0.45, about 5 L\* too light. `default_tone::measured_camera_ev` says whether a camera was measured
(`None` otherwise), so a caller can tell the user that such a profile may render a little off in brightness. Other
cameras still get 0. Test: `default_tone::tests::camera_offsets_are_by_make_and_model` (a measured Sony body, the
same-sensor bodies equal to the ZV-E10, an unmeasured one `None`).

Not derived from a raw's or a profile's metadata: the Sony raws carry no baseline exposure, and the standard profiles of
these bodies have no `BaselineExposureOffset`.

Checked against the DNG specification and left as they are: the hue/saturation map (90 × 30 × 1) and look table
(36 × 8 × 16, linear value encoding when the profile names none) are read value-major, hue, saturation and applied in
linear ProPhoto HSV; two calibration illuminants are interpolated by inverse correlated colour temperature; a profile
without `BaselineExposureOffset` adds nothing to the file's baseline exposure.
