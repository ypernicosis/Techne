# portrait tools

Ferramentas de retrato 3D do techne. O modelo final está em
`../../models/retrato_final/`; o estudo do método do vídeo está em
`../../docs/LOWPOLY.md`; o pipeline 3DDFA está em
`../../docs/lowpoly/RETRATO.md`.

## Modelo final

`models/retrato_final/face.obj` + `face_texture.jpg` — **38.365 vértices,
76.074 triângulos**, textura 730×1024 projetada da foto frontal. É uma
**superfície facial 3D** (aberta no contorno), não uma cabeça fechada. Render
frente, 3/4, perfil e turntable.

## Ferramentas

| arquivo | função | estado |
|---|---|---|
| `make_hair_alpha.py` | recorta o cabelo da foto como PNG RGBA (alfa reto) | pronto |
| `build_portrait_card.py` | face 3D + cabelo em card + pescoço/ombros; render de retrato frontal | melhor apresentação 2.5D |
| `build_lowpoly_portrait.py` | cabeça low-poly do techne + shrinkwrap na face + textura | experimental |
| `build_bust.py` | face + loft de crânio + cartão de cabelo | experimental (banda de pele) |
| `build_bust_remesh.py` | face + crânio + pescoço fundidos por voxel remesh | experimental (textura lavada) |
| `build_bust_boolean.py` | união booleana face + crânio | experimental (face não sobrevive) |

Os scripts experimentais ficam no repositório como registro do que foi tentado;
o modelo que deve ser usado é `models/retrato_final/face.obj`/`face.glb`.

## Reproduzir o modelo final

O 3DDFA e o FaceMesh exigem o venv com mediapipe/torch (ver
`docs/lowpoly/RETRATO.md`). O modelo já está gerado; para o card de cabelo:

```sh
cd techne/models/retrato_final
python ../tools/portrait/make_hair_alpha.py --front reference_front.jpg --out hair_front.png
blender -b -P ../tools/portrait/build_portrait_card.py -- "$PWD"
```

O `build_portrait_card.py` espera `face.obj`, `face_texture.jpg` e
`hair_front.png` no diretório.

## Abrir no techne

`visual studio → modelagem → importar OBJ` (ou arrastar o `.glb`) com
`forward_axis='NEGATIVE_Y'`, `up_axis='Z'`. O `.glb` abre em qualquer viewer.

## Licença

O 3DDFA_V2 é MIT; o BFM usado pelo 3DDFA tem licença acadêmica/não comercial.
A foto é dado pessoal: o modelo e a textura devem ser tratados como tal.
