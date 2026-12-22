# Glass portrait

The portrait uses the CC0 1.0 character assets distributed with
[HumanForge at b629cbc](https://github.com/abdulrehman043/humanforge/blob/b629cbc9106f0565c909c4fa15cd91e5c98b38cf/LICENSE.ASSETS.md).
The body, rig and expressions come from [MakeHuman and MPFB](https://github.com/makehumancommunity/mpfb2).
The eyes, lashes, eyebrows, teeth and tongue are MakeHuman system assets.
[Long sleek hair](https://www.makehumancommunity.org/node/2893) is by culturalibre.
[Halter gown](https://www.makehumancommunity.org/node/1855) is by MargaretToigo.

The authoring tool fits the clothes, lowers the arms and crops the model.
It writes a local asset that also works when opening pixels.html from disk.
There is no third-party runtime or remote asset request on the mirror.

## Rebuild

Run from the Glass root with Node 22 or newer. Use a temporary checkout
so dependencies and the full asset library stay outside Glass.

```sh
dest="$PWD/page/portrait-data.js"
work=$(mktemp -d)
git clone https://github.com/abdulrehman043/humanforge.git "$work/hf"
git -C "$work/hf" checkout b629cbc9106f0565c909c4fa15cd91e5c98b38cf
cp tools/portrait/bake.mts "$work/hf/portrait.mts"
(
  cd "$work" || exit
  npm install --no-audit --no-fund three@0.188.0 fflate@0.8.4 sharp@0.35.6 tsx@4.23.16
  cd hf || exit
  ../node_modules/.bin/tsx portrait.mts "$dest"
)
node --test tests/ghost.test.cjs
```

The three encoded buffers hold 36-byte vertices, 16-bit triangle indices
and three stacked 256-square alpha masks. Each vertex stores the neutral
position, normal, material, neck/head blend, UVs and six signed delta vectors.
The vertex shader applies blinks, brows, jaw, smile, pucker and stretch.
Glass estimates lip motion from caption timing and the playback envelope.
