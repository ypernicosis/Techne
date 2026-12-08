# Os estúdios do techne

O techne é uma casa com cinco estúdios e um lugar onde os produtos deles se
encontram: a **obra**. Não há modo de notas aqui; as notas ficam no ateliet.
Os dois apps compartilham o mesmo cofre e podem ficar abertos ao mesmo tempo.

```
techne (hub)
├── literature studio   livros, fanfics, roteiros
├── visual studio       imagens, storyboard, 3D e malha manual
├── cinema studio       composição, keyframes, motion, MP4
├── audio studio        trilha, corte, gravação, beat
├── dev studio          esquema, placa, código, simulação
└── obras               o pipeline que junta os cinco
```

## Telas

| | |
| --- | --- |
| ![O hub](screenshots/techne.png) | ![Uma obra](screenshots/obra.png) |
| ![Literature](screenshots/literature.png) | ![Visual](screenshots/visual.png) |
| ![Cinema](screenshots/cinema.png) | ![Cinema: .ecproj](screenshots/cinema-ecproj.png) |
| ![Modelagem 3D](screenshots/modelagem-3d.png) | ![Malha manual](screenshots/malha.png) |
| ![Audio](screenshots/audio.png) | ![Luz de sprite](screenshots/luz-de-sprite.png) |
| ![Dev: esquema](screenshots/dev-esquema.png) | ![Dev: placa](screenshots/dev-placa.png) |
| ![Baixar da internet](screenshots/download.png) | |

## O cromo dos estúdios

Cada estúdio pega a **arquitetura de informação** do programa que segue, não a
pele. O cinema tem a linha de menus, a barra de ferramentas à esquerda, o
projeto e as camadas à esquerda, o visualizador com zoom e área segura ao
centro, o inspetor de efeitos à direita e a timeline embaixo — a disposição do
EffectCraft. O dev tem as abas de camada (F.Cu, B.Cu, F.SilkS, Edge.Cuts), a
rail de ferramentas, o painel **aparência** com camadas e sobreposições e a
barra de status com coordenadas — a disposição do KiCad. A malha manual tem o
seletor de modo, a rail de ferramentas, o painel item/vista e o rodapé — a
disposição do Blender.

A voz continua a do ateliet: títulos em Playfair, rótulos em versalete
espaçado, fios de cabelo em vez de barras cheias, ícones mudos e nenhum
cinza-azulado de IDE. `src/studios/chrome.rs` guarda essa linguagem comum
(menu, rail, cabeçalho de painel, olho de camada, swatch e barra de status);
os estúdios só dizem o que querem em cada lugar.

## Baixar vídeos e áudio

`core/src/fetch.rs` chama o `yt-dlp` instalado (`YT_DLP` aponta outro) para
YouTube, Instagram, X/Twitter, TikTok, Vimeo e qualquer site suportado. O
cinema baixa em MP4 (qualidade best/1080/720/480/360) e o audio em MP3; o
histórico fica em `.obsidian/techne/downloads.json`. O download roda numa
thread, entra no cofre e aparece na mídia do estúdio. O techne não raspa os
sites: usa o extrator que já é mantido fora dele.

## Rasterizador (tinyrenderer)

`core/src/raster.rs` é um rasterizador de software em Rust, inspirado no curso
`ssloy/tinyrenderer`: transformação de visão, projeção perspectiva, clipping
do plano próximo, preenchimento por coordenadas baricêntricas, z-buffer,
normais por vértice e luz direcional. Ele desenha a malha manual do visual
studio, com grade, eixos, wireframe e faces selecionadas. A câmera orbital e o
picking continuam no `egui`; o quadro vem do rasterizador. Sem GPU e sem
dependência de renderer externo.

## Luz de sprite

`core/src/sprite_light.rs` implementa a técnica do vídeo "rim lighting on 2D
sprites in caveman terms": a luz só acende o rim quando está **atrás** do
sprite (elevação negativa), o lado vem do dot product entre a direção do
normal (normal map colorido R=x, G=y, B=z, ou gerado pela silhueta) e a luz, e
o `flip` inverte o dot product. Uma sombra suave é projetada para o lado
oposto. O resultado sai com transparência; o mesmo código vira o efeito **rim
light** de qualquer camada do cinema e um shader GLSL exportável.

## Techne e ateliet ao mesmo tempo

`src/studios/bridge.rs` encontra o executável do ateliet (`ATELIET_BIN`, o app
em `/Applications`, ou o build em `ateliet/target/{debug,release}`) e o abre
no cofre ou numa nota. O botão **ateliet** do hub abre o cofre; o **abrir no
ateliet** do literature abre a nota do livro selecionado. O contrário também
funciona: `techne <vault> --studio=literature` pode ser chamado de fora.

Os dois apps não usam IPC nem locks. O cofre é a fonte da verdade: o watcher
do techne atualiza o índice e o do ateliet faz o mesmo, então o que um grava
o outro lê. `core/src/vault_layout.rs` separa as responsabilidades: `.md` e
companhia são do ateliet; `.t*`, `.storyboard`, `.ecproj`, `.forma`, KiCad e
Gerber são do techne; imagens, áudio e vídeo são mídia compartilhada. O hub
mostra a contagem e as regras em [FORMATOS.md](FORMATOS.md).

## O que veio do ateliet

| no ateliet | no techne | código |
| --- | --- | --- |
| modo imagem | Visual → `estúdio` e `modo imagem` | `src/images_ui.rs`, `src/studios/visual.rs` |
| modo storyboard | Visual → editor `.storyboard` | `src/board_ui.rs`, `core/src/board/` |
| escrita de livro | Literature → estante, manuscrito, mundo, capa, diagramação… | `src/sc/`, `core/src/scriptorium/` |

O motor é o mesmo: `.storyboard`, as notas `scriptorium: livro/capitulo`, as
coleções e o cofre.

## Cinema: EffectCraft como referência e como formato

`core/src/compositor.rs` é um compositor de camadas com:

- `Comp` (largura, altura, fps, duração, fundo, trilha) e `Layer` (texto,
  sólido, forma, imagem, vídeo, áudio);
- `Transform` com posição, escala, rotação e âncora animáveis;
- `Animated<T>` com chaves `hold`, `linear`, `easeIn`, `easeOut` e `easeInOut`;
- opacidade, blend (normal, add, screen, multiply, overlay) e efeitos blur,
  glow, sombra, rim light, **retícula** (padrão círculo, ponto ou linha, com
  tamanho, contraste e as cores de tinta e papel) e **bordas rasgadas**
  (equilíbrio, suavidade, contraste e cores), empilháveis na ordem em que
  aparecem no inspector;
- importação do `.ecproj` do EffectCraft: composição ativa, camadas, textos,
  formas, sólidos, footages, transform e keyframes. Tempo do projeto em
  ticks `254016000000` por segundo;
- render CPU com `tiny-skia` e texto com `ab_glyph` (Inter), e exportação MP4
  com ffmpeg por pipe de RGBA (sem PNGs temporários por quadro).

A UI (`src/studios/cinema.rs`) tem painel de projeto, camadas, preview no
playhead, inspector de transform/opacidade/efeitos (inclusive **rim light**),
timeline com chaveiros, botão **importar .ecproj**, exportação **.ecproj**,
salvar/abrir **.tcinema** e o painel **baixar da internet**. O teste `o_ecproj_do_effectcraft_importa_texto_e_chaves`
usa um projeto real do EffectCraft; `exporta_um_mp4_do_compositor` verifica o
MP4 com ffprobe.

Limite conhecido: o vídeo é decodificado por quadro; o compositor é para
motion graphics e montagem curta, não para um NLE de horas.

## Visual: Forma, LLM e malha manual

- **Forma** (`src/studios/visual.rs`): editor do DSL `.forma`, botão
  **renderizar** que chama o CLI `forma eval --out .glb --render .png` e
  mostra a prévia de quatro vistas. O `.glb` entra na obra.
- **LLM** (`core/src/llm.rs`): qualquer endpoint OpenAI-compatible
  (`/v1/chat/completions`, OpenAI, DeepSeek, Groq, Ollama local). O system
  prompt pede um script Forma; o código extraído vai para o editor e é
  renderizado. A chave fica em `.obsidian/techne/llm.json`; sem chave, só
  endpoints locais.
- **Retícula** (`src/studios/print.rs` + `core/src/halftone.rs`): a galeria de
  filtros de impressão. Uma imagem da biblioteca passa por uma pilha de
  filtros — **retícula** (círculo, ponto ou linha; tamanho, contraste, cores de
  tinta e papel) e **bordas rasgadas** (equilíbrio, suavidade, contraste e as
  mesmas cores) — com prévia ao vivo. **aplicar e salvar** grava um PNG ao lado
  da original e a biblioteca o encontra na próxima varredura. O botão de
  retícula no visualizador abre a imagem direto na galeria.
- **Malha manual** (`core/src/mesh.rs` + a aba `malha manual`): malha de
  vértices e faces, cubo, importar/exportar OBJ, salvar/abrir `.tmodel`,
  seleção de vértice/aresta/face, mover/girar/escalar, extrudar, inset e
  subdividir, câmera orbital e o rasterizador de software (tinyrenderer).
  É inspirada no edit mode/BMesh do Blender, mas é código original em Rust —
  nenhum código GPL do Blender foi copiado.
- **Luz de sprite** (aba `luz de sprite`): sprite, normal map opcional,
  ângulo/elevação, largura/cor/intensidade do rim, sombra, exportação PNG,
  normal map e shader GLSL.

## Visual: renda procedural

`core/src/lace.rs` é um gerador de renda, não um filtro de textura:

- **a receita** (`LaceSpec`) define estilo, motivo, fundo, largura/altura em
  milímetros, diâmetros de fio e cordonnet, tecido, dobra e semente;
- **o desenho** (`generate`) produz fios 2D: motivos (rosa, margarida, ramo,
  medalhão, paisley, borboleta, flor-de-lis), fundos (tule hexagonal, losango,
  quadrada, correntes, pontos, barras) e borda festonada com picôs;
- **o pano** (`Cloth::build`) é uma superfície `(u,v) → Vec3` com sete campos de
  dobra (cortina, plano, caimento, ondas, vento, corpo, franzido) e sete fibras
  (chiffon, seda, tule, organza, veludo, crepe, algodão), com rigidez, opacidade
  e brilho próprios;
- **os fios em 3D** são tubos de 3 a 7 lados orientados pela normal do pano, com
  um material por face;
- **as saídas** são SVG em milímetros, OBJ + MTL com grupos (`cloth`, `ground`,
  `motif`, `cordonnet`, `bars`, `picot`, `hole`, `stitch`), PNG de estúdio
  (rasterizador por software, 2×) e a receita `.renda.json`.

Sete construções estão prontas: Chantilly, guipure, Alençon, Cluny, crochê,
eyelet (que fura a malha do pano) e point d'esprit. A mesma receita e a mesma
semente dão o mesmo resultado; `humanize` varia a colocação como uma peça feita
à mão. O manual e a pesquisa estão em [RENDA.md](RENDA.md).

A tela fica em `visual studio → renda` (`TECHNE_VISUAL_TAB=renda`), com viewport
orbital, planta em milímetros, inspetor de fios/faces e botões de exportação. O
produto entra na obra como **renda 3D** pelo `.obj` salvo em `Modelos/Renda/`.

## Dev: KiCad como referência

`core/src/eda.rs`:

- `Schematic` com componentes (R, C, L, D, LED, fonte, terra, CI), fios,
  rótulos e **netlist** por união de pontos (pino em cima de fio conta).
- `Pcb` com `Footprint`/`Pad` (posição local + rotação), `Track` (top/bottom,
  largura, net) e `Via`. `update_from_schematic` preserva as posições das
  pegadas e reatribui os nets.
- `ratsnest` (Prim por net), `drc` (clearance trilha↔trilha e trilha↔pad,
  fora da placa, conexões sem trilha).
- **KiCad**: `to_kicad_pcb` gera `.kicad_pcb` (footprints, pads, segmentos,
  vias, nets e Edge.Cuts) que o KiCad abre; **Gerber** RS-274X por camada e
  SVG.

A UI tem as abas **esquema**, **placa**, **projeto** e **simulação**. O
esquema aceita componentes, fios e rótulos; a placa recebe as pegadas,
roteia trilhas com snap, fura vias e roda DRC. É uma implementação original
das ideias do KiCad, sem código do KiCad.

## Audio

`core/src/audio.rs` tem duração (ffprobe + WAV), picos da forma de onda,
`trim_cmd` (fades 8/20 ms e ganho), `record_cmd` (AVFoundation/DirectShow/
PulseAudio) e `export_trim`. `src/studios/audio.rs` tem o player rodio, a
seleção arrastável na forma de onda, a gravação e o sequenciador 4×16 com
samples do cofre.

## A obra

`core/src/techne.rs`:

```rust
Works { items: Vec<Work> }
Work { id, title, kind, brief, assets, created, updated }
Asset { studio, path, title, role }
```

`WorkKind` decide o pipeline (Livro, Quadrinho, Filme, Álbum, Jogo, Placa,
Outro). O registro fica em `.obsidian/techne/obras.json`; **enviar para obra**
existe no cabeçalho de cada estúdio, **usar atual** em cada etapa da obra, e
**coletar obra** copia os produtos para `Obras/<slug>/` com `manifest.json` e
`obra.md`, listando o que faltou.

## Formatos

| produto | onde |
| --- | --- |
| `.storyboard` | cofre (`core/src/board/`) |
| `.comp.json` / `.ecproj` | `Filmes/` (importa o EffectCraft) |
| MP4 | `Filmes/*.mp4` (ffmpeg) |
| áudio cortado/gravado | `Áudio/Editados/`, `Áudio/Gravações/` |
| beat | `.obsidian/techne/beat.json` |
| `.forma` + `.glb` | `Modelos/` |
| `.obj` da malha | `Modelos/` |
| esquema | `Dev/esquema.json` |
| placa | `Dev/placa.json` (ou `Dev/placas/*.pcb.json`) |
| KiCad/Gerber/SVG | `Dev/placas/` |
| livro | notas `.md` do Scriptorium |
| obra coletada | `Obras/<slug>/` |

## Dependências

- **ffmpeg/ffprobe** para cinema, áudio e vídeo;
- **forma** (CLI) para modelagem paramétrica/LLM; `TECHNE_FORMA` aponta outro;
- **ateliet** para as notas; `ATELIET_BIN` aponta outro;
- endpoint/chave de LLM para o modelo escrever Forma (opcional para o resto);
- microfone para gravar áudio (permissão do sistema).

## Verificar

```sh
cargo test -p techne_core
cargo test --bin techne
cargo test -p techne_core lace   # a renda procedural
cargo run -p techne -- --studio=cinema
```

Os testes de ffmpeg/Forma se pulam com uma linha no stderr quando o programa
não está instalado.
