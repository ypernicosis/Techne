# A renda

Pesquisa e manual da ferramenta de renda procedural do **visual studio** do techne.

## A tela

![a renda no visual studio](screenshots/renda.png)

*Chantilly sobre chiffon, dobra de cortina. À esquerda a receita; no centro o
viewport 3D; à direita as medidas e os arquivos.*

| | |
| --- | --- |
| ![Chantilly](screenshots/renda-chantilly.png) | ![guipure](screenshots/renda-guipure.png) |
| Chantilly: tule hexagonal, rosa, borda festonada | Guipure: sem fundo, medalhões ligados por barras |
| ![eyelet](screenshots/renda-eyelet.png) | ![crochê](screenshots/renda-crochet.png) |
| Eyelet: o pano furado, com anéis de cetim | Crochê: correntes, margaridas, fio grosso |

## O que é renda

Renda não é um tecido no sentido comum. Um tecido é feito de fios que se cruzam
(tear) ou de laçadas que se encadeiam (malha); a renda é definida pelo **vazado**:
o fio desenha uma estrutura e os buracos entre os fios são parte do desenho. A
palavra vem do francês antigo *las*, laço ou corda, do latim *laqueus*, laço —
uma referência aos fios enlaçados que formam a peça.

A renda européia aparece no fim do século XV e começo do XVI, com a Itália e
Flandres (hoje Bélgica) como primeiros centros: Veneza ficou conhecida pela
renda de agulha, Flandres pela renda de bilro. Até o século XIX era toda feita à
mão, lenta e caríssima; a renda de máquina (Leavers, Raschel, Schiffli) baixou o
preço e popularizou o vazado. Hoje a renda é usada sobretudo como sobreposição,
barra, manga, véu, lingerie e noivas.

Duas famílias estruturais organizam quase tudo:

| família | como o desenho se sustenta | exemplos |
| --- | --- | --- |
| **com fundo** | os motivos são bordados ou trançados sobre uma rede fina (tule) | Chantilly, Alençon, point d'esprit, Schiffli |
| **sem fundo** | os motivos se ligam diretamente por barras, brides ou tranças | guipure, Venise, renda de bilro |

## Anatomia de uma peça

| parte | o que é | no motor |
| --- | --- | --- |
| **rapport** | o módulo que se repete; largura e altura em milímetros | `width_mm`, `height_mm` |
| **motivo** | a flor, folha, medalhão, paisley ou borboleta | `Motif`, desenhado por `draw_motif` |
| **fundo** | a rede que sustenta ou preenche os vazios | `Ground`: tule hexagonal, losango, quadrada, correntes, pontos, barras |
| **cordonnet** | o fio mais grosso que contorna o motivo e dá relevo | `ThreadKind::Cordonnet`, diâmetro `cordonnet_mm` |
| **barras / brides** | ligações retas ou curvas entre motivos, típicas da guipure | `ThreadKind::Bar` |
| **picô** | pequenas alças ou argolinhas no contorno e na borda | `ThreadKind::Picot` |
| **borda festonada** | arcos de meio-círculo que fecham a barra | `draw_borders` |
| **fio de fundo** | o fio fino da rede | `thread_mm`, `ThreadKind::Ground` |

Uma peça de renda também tem **direção**: o rapport é desenhado para ser cortado
e costurado com o motivo principal posicionado, não cortado ao meio. Por isso a
ferramenta mostra a planta em milímetros e permite escolher onde o motivo cai.

## Os tipos que a ferramenta constrói

Cada estilo muda a **construção**, não só a cor ou a textura.

| estilo | construção | no motor |
| --- | --- | --- |
| **Chantilly** | tule fino, florais dispersos, cordonnet fino, borda festonada; caimento macio | fundo hexagonal, rosa, chiffon, cortina |
| **Guipure** | sem rede; motivos pesados e em relevo ligados por barras | fundo `Bars`, medalhão, organza, caimento |
| **Alençon** | renda de agulha com contorno cordado duplo, picôs e relevo, sobre tule | rosa com contorno duplo, tule, seda, corpo |
| **Cluny** | renda de bilro geométrica, rodas e losangos, algodão estável | rede losango, medalhão, algodão, plano |
| **Crochê** | laçadas de crochê, fio grosso, textura casual | fundo de correntes, margarida, algodão |
| **Eyelet** | o próprio pano é furado e o buraco recebe um anel bordado; não é rede | furos no pano, anéis e pontos de cetim |
| **Point d'esprit** | tule pontuado, motivos pequenos e espaçados | fundo de pontos, flor-de-lis, tule |

O motor também aceita qualquer combinação: um motivo de rosa com fundo de barras
vira uma guipure floral; um medalhão com tule hexagonal vira uma renda
geométrica. O estilo é um ponto de partida, não uma camisa de força.

## O motor

```
LaceSpec
  │
  ├─ generate() ──► Pattern 2D (fios em milímetros)
  │                   ├─ placements()  → motivos no rapport
  │                   ├─ draw_motif()  → rosa, margarida, ramo, medalhão…
  │                   ├─ draw_ground() → tule, losango, correntes, pontos
  │                   ├─ draw_bars()   → barras da guipure
  │                   └─ draw_borders()→ festão, picôs, ornamentos
  │
  ├─ Cloth::build() ──► pano (u,v) → superfície com dobras + normais
  │
  ├─ LaceDoc::build() ─► Thread3 (polilinhas 3D sobre o pano)
  │
  ├─ to_svg()  → padrão plano em mm (laser, bordado, plotter)
  ├─ model()   → Mesh com tubos de fio + pano, materiais por face
  ├─ to_obj()  → OBJ + MTL (Blender, Forma, visualizadores)
  └─ render_preview() → PNG com rasterizador por software (z-buffer, 2×)
```

### Da receita ao desenho

`generate` trabalha em milímetros. O rapport é dividido em uma grade de motivos
(`placements`) com jitter determinístico; entre os motivos entram pequenas
margaridas de preenchimento conforme `density`. Cada motivo é desenhado num
`Pen` local (coordenadas de raio 10) e transformado por rotação, escala e
translação. O fundo é desenhado depois, recortado no retângulo do rapport
(Liang–Barsky para as linhas), com arestas de hexágonos compartilhadas e
deduplicadas. A guipure não tem fundo: `draw_bars` liga cada motivo aos dois ou
três vizinhos mais próximos com uma curva quadrática e um picô no meio.

O resultado é `Pattern { threads, placements, motifs }`, com cada fio etiquetado
como `Ground`, `Motif`, `Cordonnet`, `Bar`, `Picot`, `HoleRing` ou `Stitch`.

### O pano e as dobras

O pano é uma função `drape_point(spec, u, v)` sobre o rapport normalizado. As
dobras não são uma simulação física: são campos determinísticos inspirados no
comportamento de cada fibra. A normal é calculada por diferenças finitas e é o
que orienta os tubos de fio, de modo que a renda acompanha a dobra em vez de
flutuar sobre ela.

| dobra | campo | uso |
| --- | --- | --- |
| `cortina` | seno em `u`, amplitude crescendo para a barra | Chantilly, véu, cortina |
| `plano` | `z = 0` | leitura do rapport, Cluny, mesa |
| `caimento` | barriga em `z` + barra em catenária | manto, xale, guipure |
| `ondas` | seno radial com queda exponencial | xale sobre os ombros |
| `vento` | duas senoides diagonais + cisalhamento | pano ao vento |
| `corpo` | painel frontal em cilindro elíptico com cintura | bodice, blusa, Alençon |
| `franzido` | dobras concentradas no topo, abrindo embaixo | drapeado, manga |

A forma da onda muda com a fibra (`wave`): chiffon tem cristas cheias, tule tem
cristas mais estreitas e numerosas, veludo tem dobras largas. A fibra também
define a opacidade e o brilho usados na prévia.

### Tipos de tecido

| tecido | rigidez | opacidade | brilho | dobra sugerida (amp, freq, caimento) |
| --- | --- | --- | --- | --- |
| chiffon | 12% | 42% | 28% | 16 mm, 3.4, 26 mm |
| seda | 30% | 74% | 82% | 12 mm, 2.6, 18 mm |
| tule | 82% | 20% | 10% | 6 mm, 4.2, 6 mm |
| organza | 68% | 36% | 52% | 8 mm, 3.0, 10 mm |
| veludo | 42% | 97% | 18% | 20 mm, 1.7, 30 mm |
| crepe | 50% | 92% | 14% | 14 mm, 2.1, 22 mm |
| algodão | 62% | 96% | 6% | 11 mm, 2.3, 16 mm |

Ao trocar o tecido, os três controles de dobra recebem os valores sugeridos da
fibra (o botão de restaurar o estilo volta ao padrão). A fibra continua afetando
a forma da onda, o brilho e a opacidade da prévia.

### Os fios em 3D

Cada polilinha 2D é reamostrada (passo de 1,1 a 3,2 mm, conforme o diâmetro do
fio), mapeada para o pano e convertida em um tubo de 3 a 7 lados. O referencial
do tubo é a normal do pano projetada perpendicular à tangente; isso evita o
"twist" que aparece quando se usa um vetor arbitrário. Cada face do tubo guarda
seu material, então o OBJ sai com grupos e `usemtl` separados: `cloth`, `ground`,
`motif`, `cordonnet`, `bars`, `picot`, `hole`, `stitch`.

O `LaceDoc` guarda as polilinhas 3D para o viewport (rápido, sem tubos) e constrói
a malha de tubos só na exportação ou no PNG. Uma peça Chantilly de 150 × 200 mm
tem cerca de 4.800 fios, 29 mil pontos e 169 mil faces; a malha é densa o
suficiente para impressão 3D ou render, e a prévia interativa não sofre com ela.

### Eyelet

Eyelet não é uma rede: é o pano furado. O motor gera uma grade escalonada de
ilhas, recorta os quads do pano cujo centro cai dentro do furo, e desenha três
anéis por ilha: o contorno do buraco, o anel de cetim (18 pontos radiais) e
pontos de sombra em volta. A resolução do pano sobe para 96 divisões na largura
para que o furo não fique quadrado. O resultado no OBJ tem buracos reais na
malha, não uma textura.

## A interface

`visual studio → renda` (ou `TECHNE_VISUAL_TAB=renda`).

- **estilo**: sete chips que trocam a receita inteira, mantendo tamanho, semente
  e tecido.
- **motivo / fundo**: combinações livres.
- **o rapport**: largura, altura, escala do motivo, densidade, semente e
  `humanize` (0 = repetição perfeita de máquina; 1 = colocação de mão).
- **os fios**: diâmetro do fio, cordonnet, malha do fundo, picô, borda, lados do
  tubo.
- **o tecido**: sete fibras, cor do pano, rigidez/brilho/opacidade.
- **a dobra**: sete campos, amplitude, frequência, caimento, torção e envoltório
  do corpo.
- **a cor do fio**: seis paletas e color picker.
- **viewport**: arraste para girar, roda para aproximar, duplo clique enquadra;
  `3D` / `plano`; o plano mostra a planta em milímetros e, no eyelet, os furos.
- **inspetor**: fios, motivos, pontos, comprimento, triângulos, ilhas e tempo de
  geração; botões `SVG`, `OBJ`, `PNG`, `JSON` e `salvar tudo`.
- **receitas no cofre**: toda peça salva deixa um `.renda.json` que pode ser
  reaberto e reproduzido.

### Arquivos

Tudo sai em `Modelos/Renda/`:

| arquivo | conteúdo |
| --- | --- |
| `<slug>.renda.json` | a receita completa (estilo, motivo, fundo, fios, tecido, dobra, semente) |
| `<slug>.svg` | o rapport plano, em milímetros, com grupos por material |
| `<slug>.obj` + `<slug>.mtl` | a renda 3D sobre o pano, com materiais |
| `<slug>.png` | prévia de estúdio 1200 × 900, com antisserrilhado 2× |

O SVG usa `width="…mm"` e `viewBox` em milímetros, então laser, plotter de
corte e máquinas de bordado recebem a escala certa. O OBJ usa Y para cima, o
mesmo eixo do visualizador do techne e do Forma.

## Determinismo

Toda a variação vem de `hash3(seed, col, row)`; não há `rand` nem estado global.
A mesma receita e a mesma semente produzem o mesmo SVG, o mesmo OBJ e o mesmo
PNG. `humanize` só desloca e gira os motivos; os fios continuam sobre o pano.

## Limites conhecidos

- Não é uma simulação de tecido: não há colisão, gravidade integrada, costura ou
  avatares. As dobras são campos paramétricos, o que é rápido, previsível e
  suficiente para visualização e impressão.
- O SVG é um desenho de fios, não um arquivo de bordado (`.dst`, `.pes`) nem um
  arquivo de máquina de renda. Ele serve de base para esses fluxos.
- O OBJ não tem UV nem textura: os materiais são cores por face. Para um render
  final, o caminho é abrir o OBJ no Blender/Forma e dar shader aos grupos.
- A prévia interativa desenha polilinhas, não tubos; o PNG e o OBJ usam os tubos.
- O eyelet recorta buracos por centro de quad; a borda do furo é regularizada
  pelo anel de fio, não por uma malha adaptativa.

## Verificar

```sh
cargo test -p techne_core lace
cargo test --bin techne
cargo run -p techne -- --studio=visual
```

Os testes de `core/src/lace.rs` cobrem: cada estilo gera fios e pano; a mesma
semente repete o desenho; Chantilly tem fundo e guipure tem barras; o pano plano
e o dobrado diferem; o veludo dobra mais fundo que o tule; os fios ficam sobre a
superfície; o OBJ volta pelo `Mesh::from_obj`; o SVG tem grupos e milímetros; o
PNG tem pixels de renda; o eyelet fura o pano; a receita JSON ida e volta; e os
materiais cobrem todos os fios.

## Fontes

- Kiki Textiles, *What Is Lace? The Complete Lace Fabric Guide* (2026):
  <https://www.kikitextiles.com/blogs/textile/what-is-lace>
- Meijara Textile, *Pattern & Design Development in Lace Fabrics: A
  Comprehensive Guide* (2026):
  <https://www.mjlace.com/blog/pattern-design-development-in-lace-fabrics-a-comprehensive-guide>
- Irvine, *Lace tessellations: a mathematical model for bobbin lace and an
  exhaustive combinatorial search for patterns*:
  <https://www.semanticscholar.org/paper/Lace-tessellations%3A-a-mathematical-model-for-bobbin-Irvine/97f8a79cdb56b3bdebc63ab5d53cc2ec1593ba96>
- Heffer, *Reimagining lace in a digital space* (2021):
  <https://journals.oslomet.no/formakademisk/article/view/4408/3943>
