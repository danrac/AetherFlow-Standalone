# Storyboard to animation pilot

Write a short direction for Nawa. The local text planner selects drawings from the approved Tall Toe-Place Sneak and puts them on an editable AetherFlow timeline. The supported actions are a still watch or pause and the high-knee sneak. The catalog covers three source poses and the corresponding motion reference sheet. The first pass supports up to three shots and 96 frames at 24 fps.

## Edit the board

Open `Storyboard.afp`. The Timeline shows the drawn poses as timed clips. Trim adjoining clips so they meet at the requested pose change. Extend or trim the final pose to the composition end. Save the board beside its `Boards/` folder. The original sequence is available from `Plan.json` and the attached motion reference.

The first pose of each shot has a layer marker. Right-click it to change the director note. For a precise pause, start the note with **Hold 8 frames.** and then add the direction. The frame count determines when interpolation begins. Free-form notes remain visible in the plan and receipt.

## Generate a draft

These commands use the existing Standalone generation interpreter. Replace `$BOARD_DIR` with a new folder under the Sugi & Nawa pilot on FrameFusion_C and `$PRIOR_DRAFT` with one of the generated draft folders inside it.

```sh
cd /Volumes/FrameFusion_C/AetherFlow-Standalone
.tooling/generation/venv/bin/python -B tools/generation/storyboard_pilot.py plan "$BOARD_DIR" \
  --prompt 'Create two Nawa shots at 24 fps. Nawa watches for 12 frames. Then Nawa holds for six frames and takes one cautious high-knee sneak step. Make the second shot 23 frames in total.'
.tooling/generation/venv/bin/python -B tools/generation/storyboard_pilot.py animate "$BOARD_DIR/Storyboard.afp"
.tooling/generation/venv/bin/python -B tools/generation/storyboard_pilot.py animate "$BOARD_DIR/Storyboard.afp" \
  --shot shot-02 --previous "$PRIOR_DRAFT"
```

Every animation run creates a new draft folder with `Animation.afp`, `Draft.json`, and generated PNGs. Open the draft to play it immediately. To attach a finished draft to the authored project, open the matching saved storyboard, choose **File → Scripts…**, select the draft's **Apply Animation.py**, and click **Run & Preview**. Confirm the proposed additions with **Apply Edit**. Studio can undo the application in one step. Keep the generated media folder with the draft. If the storyboard changes while the draft is in progress, save and generate a new draft before applying it.

## Measured December 4, 2026

The example used an installed Qwen 2.5 Coder 7B at about 9 seconds of planner time on the M4. The verified 4.36 GiB model copy lives under `/Volumes/FrameFusion_C/AetherFlow-Local-AI/models/ollama-storyboard`. The temporary Ollama runner used Metal for all 29 layers and could connect only over loopback. RIFE Metal used the pinned SSD package with the network denied. The 35-frame draft took about one second.

The revision verification used AetherFlow's native bridge to move the middle pose from frame 26 to 28 and extend the six-frame hold to eight. The changed shot was generated again, and the untouched 12-frame shot was copied with identical PNG hashes. All 35 final renders matched their staged frames exactly. A native prepared transaction applied and undid a draft, and a stale draft was refused. The interactive Studio click path still needs a live pass.

The planner selects existing approved poses using text and catalog metadata. RIFE interpolates between the timed drawings and preserves the exact approved anchor pixels. It does not synthesize new storyboard illustrations or follow arbitrary motion instructions. The library is presently limited to this Nawa study, and output is an animation draft for artist review. Support for additional characters, reference-image drawing generation, new motion from text, and dedicated Studio controls remains open. See the [local generation initiative](GENERATION-INITIATIVE.md) and the [line-art pilot](SUGI-NAWA-LINEART-PILOT.md).
