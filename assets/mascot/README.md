# Amy

Amy is a Jack Russell Terrier: small, fast, and she does not let go. Her pink bandana and the pink tip of her tail are the
pink of the `y` in the logo.

| | | |
| :---: | :---: | :---: |
| <img alt="Amy sits and tilts her head" src="sit.webp" height="160"><br>`sit` | <img alt="Amy runs" src="run.webp" height="160"><br>`run` | <img alt="Amy waves with a big paw" src="wave.webp" height="160"><br>`wave` |
| <img alt="Amy wants you to throw the ball" src="bow.webp" height="160"><br>`bow` | <img alt="Amy, round as a mochi" src="mochi.webp" height="160"><br>`mochi` | <img alt="The head of Amy" src="head.webp" height="160"><br>`head`, for icons |
| <img alt="Amy raises a mug of beer" src="cheers.webp" height="160"><br>`cheers`, for AmyBrew | <img alt="Amy drinks from a mug of beer" src="sip.webp" height="160"><br>`sip`, for AmyBrew | <img alt="Amy with a blue helmet holds a thumb up" src="build.webp" height="160"><br>`build`, for AmyBuild |
| <img alt="Amy stacks blue bricks" src="stack.webp" height="160"><br>`stack`, for AmyBuild | <img alt="Amy holds a pencil as tall as she is" src="pencil.webp" height="160"><br>`pencil`, for Amy Edit | <img alt="Amy listens with a stethoscope" src="stethoscope.webp" height="160"><br>`stethoscope`, for System Status |
| <img alt="Amy plays the electric guitar, sewn as a patch" src="rocker.webp" height="160"><br>`rocker` | <img alt="Amy in a leather jacket winks, on a round patch of denim" src="rocker-patch.webp" height="160"><br>`rocker-patch` | <img alt="Amy holds a green shovel" src="shovel.webp" height="160"><br>`shovel`, for amyrm |

## Reference

Every new picture starts from these two, so that she stays the same dog.

<img alt="Amy in a T-pose from the front, half from the side, from the side and from the back" src="reference/t-pose.webp" width="640">

<img alt="Six faces: calm, happy, thinking, surprised, determined, asleep" src="reference/expressions.webp" width="480">

The third face is also a file of its own, `think`.

- The **tan** ear and patch are on her right side, the **brown** ones on her left. From the front, tan is on the left of the picture.
- The bandana is knotted at her left. The tail has a tan spot at its root and a pink tip.
- Her head is a little more than half of her height.

| White | Tan | Brown | Outline | Pink | Cheeks |
| :---: | :---: | :---: | :---: | :---: | :---: |
| `#FCF5F2` | `#E78E4F` | `#834A41` | `#4E2A2A` | `#E13D66` | `#FDB5B7` |

## Drawing a new one

The pictures were made with ChatGPT, and `shovel` with Codex. For a tool of its own, such as the formatter, Amy gets **one** object and **one** new colour.
Everything else stays. Attach both reference pictures and send this, with the two lines in brackets filled in:

```text
Image 1 is the character sheet of Amy, image 2 shows her faces. Draw one new picture of exactly this dog.

POSE: [standing on her hind legs, combing a tangled pair of curly braces until they are straight, face "determined"]
OBJECT: [a large comb. Its colour, teal #12B886, appears only on the comb]

KEEP: proportions, markings and the side they are on, eyes with two highlights, bandana, pink tail tip, dark brown
outline of the same thickness, flat colours with one crisp shadow and a few highlights. Do not redesign her.

COMPOSITION: square, one character in the middle, nothing cut off, about 10% empty space on every side. She and the object
must be recognizable at 32 px. Fully transparent background, PNG.

DO NOT ADD: text, letters other than the braces, watermark, white sticker border, shadow on the ground, scenery, checkerboard.
```

What the tools have so far:

| Tool | Object | Colour | Pose |
| --- | --- | --- | --- |
| AmyBrew, `cheers` | a rounded glass mug with a white foam crown | golden yellow `#FFC22E`, only in the mug | standing, raising the mug as for a toast, the other paw on her hip, open happy mouth |
| AmyBrew, `sip` | the same mug | the same | sitting, both paws around the mug, eyes closed, foam on the tip of her nose |
| AmyBuild, `build` | a builder's helmet | blue `#2F80ED`, only on the helmet | standing, one thumb up |
| AmyBuild, `stack` | toy bricks | the same, only on the bricks | leaning forward, both paws on the highest of three bricks, face "determined" |
| Amy Edit, `pencil` | a pencil as tall as she is | violet `#7C5CFF`, only on the pencil | sitting, both paws around it like a lance, face "determined" with a small smile |
| System Status, `stethoscope` | a stethoscope | blue `#2E95FF`, only on it | standing, the round piece held out, the other paw on her hip, face "thinking" |
| amyrm, `shovel` | a shovel, almost as tall as she is | green `#2FB344`, only on the shovel, the shaft darker | standing, one paw around the shaft, the other on her hip, face "happy" |

If something is wrong, change one thing at a time: "Change only the comb. Keep everything else the same."

## As a patch

Sewn like the patches on jeans, as in the equalizer. Codex drew these two: `codex exec -i reference/t-pose.webp -i reference/expressions.webp`
with the text above, but this instead of the outline and the flat colours:

```text
MATERIAL: real embroidery. Dense satin stitch whose direction follows each shape, slightly raised, few clean colour areas,
a soft sheen on the thread. A thick, even, overlocked (merrowed) edge in brass gold #C9A25A runs all around the patch. It
must still be readable when it is only 56 pixels high: big simple shapes, strong contrast, no tiny details.
```
